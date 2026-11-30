//! One IMAP session. Each command uses one store snapshot.

mod bytes;
mod command;

use std::collections::BTreeSet;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use imap_codec::imap_types::auth::AuthMechanism;
use imap_codec::imap_types::core::Tag;
use imap_codec::imap_types::response::{Capability, Code};
use peekbox_store::ReadStore;

use crate::wire;

use bytes::Step;
pub use bytes::{literal_header_end, literal_reject, literal_skip, missed_literal, LiteralReject};
pub use command::{id_reply, needs_auth};

enum Phase {
    NotAuth,
    Auth,
    Idle,
    Logout,
}

#[derive(Clone)]
struct Selected {
    account: String,
    mailbox_id: String,
    pin: BTreeSet<String>,
    /// UID order from the last accepted view. Sequence 1 is the first uid.
    uids: Vec<u32>,
    pinned_at: Instant,
}

/// A read-only IMAP session over one store.
#[must_use]
pub struct Session<S> {
    store: S,
    accounts: Vec<String>,
    plain: bool,
    phase: Phase,
    buffer: Vec<u8>,
    discard: usize,
    /// End index of a mailbox literal that already got one `+`.
    mailbox_plus: Option<usize>,
    selected: Option<Selected>,
    idle_tag: Option<Tag<'static>>,
    max_pin_secs: u64,
    command_names: Vec<&'static str>,
}

/// Capability names for one socket.
/// The list always includes `BINARY`, `BINARY.PEEK`, and `SPECIAL-USE`.
/// `plain` adds `LOGINDISABLED`.
/// `before_login` on TLS adds the auth mechanisms.
/// After login, the list adds neither.
#[must_use]
pub fn caps(plain: bool, before_login: bool) -> Vec<Capability<'static>> {
    let mut caps = vec![
        Capability::Imap4Rev1,
        Capability::Idle,
        Capability::Unselect,
        Capability::Namespace,
        Capability::Id,
        Capability::Binary,
    ];
    if let Ok(peek) = Capability::try_from("BINARY.PEEK") {
        caps.push(peek);
    }
    if let Ok(special) = Capability::try_from("SPECIAL-USE") {
        caps.push(special);
    }
    if plain {
        caps.push(Capability::LoginDisabled);
    } else if before_login {
        caps.push(Capability::Auth(AuthMechanism::Plain));
        caps.push(Capability::Auth(AuthMechanism::Login));
        caps.push(Capability::Auth(AuthMechanism::OAuthBearer));
        caps.push(Capability::Auth(AuthMechanism::XOAuth2));
    }
    caps
}

impl<S: ReadStore> Session<S> {
    /// A plain session. `LOGIN` is disabled.
    pub fn plain(store: S, accounts: Vec<String>) -> Self {
        Self::open(store, accounts, true, Phase::NotAuth)
    }

    /// An authenticated session for command tests.
    pub fn authenticated(store: S, accounts: Vec<String>) -> Self {
        Self::open(store, accounts, false, Phase::Auth)
    }

    /// Set the pin age limit in seconds.
    ///
    /// `IDLE` ends when the pin age reaches `max_pin_secs`.
    pub fn set_max_pin_secs(&mut self, max_pin_secs: u64) {
        self.max_pin_secs = max_pin_secs;
    }

    /// The greeting, including the capability list.
    #[must_use]
    pub fn greeting(&self) -> Vec<u8> {
        wire::greeting(Code::capability(self.caps()).ok())
    }

    /// Accept client bytes and return the server bytes.
    #[must_use]
    pub fn push(&mut self, input: &[u8]) -> Vec<u8> {
        self.command_names.clear();
        if self.logged_out() {
            return Vec::new();
        }
        if matches!(self.phase, Phase::Idle) && self.pin_expired() {
            return self.end_for_pin();
        }
        self.buffer.extend_from_slice(input);
        let mut out = Vec::new();
        loop {
            match self.step() {
                Step::Need => break,
                Step::Out(bytes) if bytes.is_empty() => break,
                Step::Out(bytes) => out.extend(bytes),
            }
        }
        out
    }

    /// Poll a running `IDLE`. An unchanged mailbox sends nothing.
    #[must_use]
    pub fn poll_idle(&mut self) -> Vec<u8> {
        if !matches!(self.phase, Phase::Idle) {
            return Vec::new();
        }
        if self.pin_expired() {
            return self.end_for_pin();
        }
        self.exists_result()
    }

    /// Report whether `LOGOUT` has completed.
    #[must_use]
    pub fn logged_out(&self) -> bool {
        matches!(self.phase, Phase::Logout)
    }

    /// Command names that the last [`push`](Self::push) handled, in order.
    #[must_use]
    pub fn command_names(&self) -> &[&str] {
        self.command_names.as_slice()
    }

    fn open(store: S, accounts: Vec<String>, plain: bool, phase: Phase) -> Self {
        Self {
            store,
            accounts,
            plain,
            phase,
            buffer: Vec::new(),
            discard: 0,
            mailbox_plus: None,
            selected: None,
            idle_tag: None,
            max_pin_secs: 86_400,
            command_names: Vec::new(),
        }
    }

    fn caps(&self) -> Vec<Capability<'static>> {
        caps(self.plain, matches!(self.phase, Phase::NotAuth))
    }
}

/// Serve one plain connection.
///
/// The socket advertises `LOGINDISABLED` and rejects `LOGIN`.
///
/// # Errors
///
/// Returns an io error when the socket accept, read, or write fails.
pub fn serve_plain<S: ReadStore>(
    listener: &TcpListener,
    store: S,
    accounts: Vec<String>,
) -> io::Result<()> {
    let (mut stream, _) = listener.accept()?;
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    let mut session = Session::plain(store, accounts);
    stream.write_all(&session.greeting())?;
    let mut buf = [0; 4096];
    while !session.logged_out() {
        match read_chunk(&mut stream, &mut buf)? {
            None => break,
            Some(bytes) => {
                let out = session.push(bytes);
                if !out.is_empty() {
                    stream.write_all(&out)?;
                    stream.flush()?;
                }
            }
        }
    }
    Ok(())
}

fn read_chunk<'a>(stream: &mut TcpStream, buf: &'a mut [u8]) -> io::Result<Option<&'a [u8]>> {
    loop {
        match stream.read(buf) {
            Ok(0) => return Ok(None),
            Ok(n) => return Ok(Some(&buf[..n])),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err)
                if err.kind() == io::ErrorKind::WouldBlock
                    || err.kind() == io::ErrorKind::TimedOut =>
            {
                return Ok(None);
            }
            Err(err) => return Err(err),
        }
    }
}
