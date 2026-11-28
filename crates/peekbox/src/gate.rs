//! Pre-auth gate. A success yields account tokens. A refusal is one NO line.

use std::time::Instant;

use imap_codec::decode::{AuthenticateDataDecodeError, CommandDecodeError, Decoder};
use imap_codec::imap_types::auth::{AuthMechanism, AuthenticateData};
use imap_codec::imap_types::command::{Command, CommandBody};
use imap_codec::imap_types::core::Tag;
use imap_codec::imap_types::response::Code;
use imap_codec::imap_types::secret::Secret;
use imap_codec::{AuthenticateDataCodec, CommandCodec};
use peekbox_auth::{login_username, Directory, User};
use peekbox_imap::reject::is_write;
use peekbox_imap::{id_reply, literal_reject, missed_literal, reply_line, LiteralReject};
use zeroize::Zeroize;

use crate::wire;

const MAX_LINE: usize = 1_048_576;
const MAX_SASL: usize = 16 * 1024;

/// What the socket loop records. None of these fields is a secret.
#[derive(Clone, Copy)]
pub(crate) enum Note {
    Auth { mechanism: &'static str, ok: bool },
    Command { name: &'static str, seconds: f64 },
    Fail(Fail),
}

/// A pre-auth failure class.
#[derive(Clone, Copy)]
pub(crate) enum Fail {
    Parse,
    Protocol,
}

/// Account tokens for one accepted user.
pub(crate) struct Authed {
    pub accounts: Vec<String>,
}

/// Bytes before login. After success, leftover bytes belong to the session.
pub(crate) struct Gate {
    directory: Directory,
    buffer: Vec<u8>,
    discard: usize,
    phase: Phase,
    ready: Option<Authed>,
    notes: Vec<Note>,
}

enum Phase {
    Command,
    Sasl { tag: String, kind: Kind },
    Done,
    Logout,
}

enum Kind {
    Plain,
    Bearer,
    Xoauth,
    User,
    Password(ZeroBuf),
}

struct ZeroBuf(Vec<u8>);

impl ZeroBuf {
    fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl Drop for ZeroBuf {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

enum Action {
    Need,
    Out(Vec<u8>),
    Stop(Vec<u8>),
}

impl Gate {
    pub(crate) fn new(directory: Directory) -> Self {
        Self {
            directory,
            buffer: Vec::new(),
            discard: 0,
            phase: Phase::Command,
            ready: None,
            notes: Vec::new(),
        }
    }

    pub(crate) fn greeting() -> Vec<u8> {
        wire::greeting()
    }

    pub(crate) fn push(&mut self, input: &[u8]) -> Vec<u8> {
        if matches!(self.phase, Phase::Done | Phase::Logout) {
            self.buffer.extend_from_slice(input);
            return Vec::new();
        }
        self.buffer.extend_from_slice(input);
        let mut out = Vec::new();
        loop {
            if self.over_limit() {
                out.extend(self.fail_limit());
                break;
            }
            match self.step() {
                Action::Need => break,
                Action::Out(bytes) if bytes.is_empty() => break,
                Action::Out(bytes) => out.extend(bytes),
                Action::Stop(bytes) => {
                    out.extend(bytes);
                    break;
                }
            }
        }
        out
    }

    pub(crate) fn drain_notes(&mut self) -> Vec<Note> {
        std::mem::take(&mut self.notes)
    }

    pub(crate) fn account_label(&self) -> String {
        self.ready
            .as_ref()
            .and_then(|ready| ready.accounts.first().cloned())
            .unwrap_or_default()
    }

    pub(crate) fn take_authed(&mut self) -> Option<Authed> {
        self.ready.take()
    }

    pub(crate) fn take_pending(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.buffer)
    }

    pub(crate) fn logged_out(&self) -> bool {
        matches!(self.phase, Phase::Logout)
    }

    fn over_limit(&self) -> bool {
        let max = if matches!(self.phase, Phase::Sasl { .. }) {
            MAX_SASL
        } else {
            MAX_LINE
        };
        self.buffer.len() > max
    }

    fn fail_limit(&mut self) -> Vec<u8> {
        let sasl = match &self.phase {
            Phase::Sasl { tag, kind } => Some((tag.clone(), kind.mechanism())),
            Phase::Command | Phase::Done | Phase::Logout => None,
        };
        self.buffer.clear();
        self.discard = 0;
        self.phase = Phase::Command;
        self.notes.push(Note::Fail(Fail::Protocol));
        if let Some((tag, mechanism)) = sasl {
            self.denied(Some(&tag), mechanism)
        } else {
            wire::untagged_bad("line too long")
        }
    }

    fn step(&mut self) -> Action {
        if self.drain_discard() {
            return Action::Need;
        }
        match std::mem::replace(&mut self.phase, Phase::Command) {
            Phase::Logout => {
                self.phase = Phase::Logout;
                Action::Need
            }
            Phase::Done => {
                self.phase = Phase::Done;
                Action::Need
            }
            Phase::Command => self.step_command(),
            Phase::Sasl { tag, kind } => self.step_sasl(tag, kind),
        }
    }

    fn drain_discard(&mut self) -> bool {
        if self.discard == 0 {
            return false;
        }
        let buffer = std::mem::take(&mut self.buffer);
        match literal_reject(buffer, self.discard) {
            LiteralReject::Need { buffer, discard } => {
                self.buffer = buffer;
                self.discard = discard;
                true
            }
            LiteralReject::Pass(buffer) => {
                self.buffer = buffer;
                self.discard = 0;
                false
            }
            LiteralReject::Bad { rest, discard } | LiteralReject::ReadOnly { rest, discard } => {
                self.buffer = rest;
                self.discard = discard;
                discard != 0
            }
        }
    }

    fn step_command(&mut self) -> Action {
        let buffer = std::mem::take(&mut self.buffer);
        if buffer.is_empty() {
            return Action::Need;
        }
        let tag = Self::tag_text(&buffer);
        match literal_reject(buffer, 0) {
            LiteralReject::Pass(buffer) => self.decode_command(buffer),
            LiteralReject::Need { buffer, discard } => {
                self.buffer = buffer;
                self.discard = discard;
                Action::Need
            }
            LiteralReject::Bad { rest, discard } => {
                self.literal_out(tag.as_deref(), rest, discard, false)
            }
            LiteralReject::ReadOnly { rest, discard } => {
                self.literal_out(tag.as_deref(), rest, discard, true)
            }
        }
    }

    fn decode_command(&mut self, buffer: Vec<u8>) -> Action {
        match CommandCodec::new().decode(&buffer) {
            Ok((rest, command)) => {
                let started = Instant::now();
                let response = self.dispatch(&command);
                let name = command.body.name();
                self.notes.push(Note::Command {
                    name,
                    seconds: started.elapsed().as_secs_f64(),
                });
                self.buffer = rest.to_vec();
                if matches!(self.phase, Phase::Done | Phase::Logout) {
                    Action::Stop(response)
                } else {
                    Action::Out(response)
                }
            }
            Err(CommandDecodeError::Incomplete) => {
                self.buffer = buffer;
                Action::Need
            }
            Err(CommandDecodeError::LiteralFound { tag, .. }) => {
                let owned = tag.as_ref().to_string();
                self.miss_line(buffer, &owned)
            }
            Err(CommandDecodeError::Failed) => self.fail_line(buffer),
        }
    }

    fn step_sasl(&mut self, tag: String, kind: Kind) -> Action {
        let buffer = std::mem::take(&mut self.buffer);
        if buffer.is_empty() {
            self.phase = Phase::Sasl { tag, kind };
            return Action::Need;
        }
        match AuthenticateDataCodec::new().decode(&buffer) {
            Ok((rest, data)) => {
                self.buffer = rest.to_vec();
                let response = self.sasl_ok(&tag, kind, data);
                if matches!(self.phase, Phase::Done | Phase::Logout) {
                    Action::Stop(response)
                } else {
                    Action::Out(response)
                }
            }
            Err(AuthenticateDataDecodeError::Incomplete) => {
                self.phase = Phase::Sasl { tag, kind };
                self.buffer = buffer;
                Action::Need
            }
            Err(AuthenticateDataDecodeError::Failed) => {
                let nl = buffer.iter().position(|byte| *byte == b'\n');
                if let Some(nl) = nl {
                    self.buffer = buffer[nl + 1..].to_vec();
                } else {
                    self.buffer.clear();
                }
                self.notes.push(Note::Fail(Fail::Parse));
                Action::Out(self.denied(Some(&tag), kind.mechanism()))
            }
        }
    }

    fn literal_out(
        &mut self,
        tag: Option<&str>,
        rest: Vec<u8>,
        discard: usize,
        read_only: bool,
    ) -> Action {
        self.buffer = rest;
        self.discard = discard;
        self.notes.push(Note::Fail(Fail::Parse));
        let Some(tag) = tag.and_then(wire::owned_tag) else {
            return Action::Out(wire::untagged_bad("literal"));
        };
        if read_only {
            Action::Out(wire::no(&tag, Some(Code::ReadOnly), "read-only"))
        } else {
            Action::Out(wire::bad(&tag, "literal"))
        }
    }

    fn miss_line(&mut self, buffer: Vec<u8>, tag: &str) -> Action {
        match missed_literal(buffer) {
            LiteralReject::Need { buffer, .. } => {
                self.buffer = buffer;
                Action::Need
            }
            LiteralReject::Bad { rest, .. } => {
                self.buffer = rest;
                self.notes.push(Note::Fail(Fail::Parse));
                let Some(tag) = wire::owned_tag(tag) else {
                    return Action::Out(wire::untagged_bad("literal"));
                };
                Action::Out(wire::bad(&tag, "literal"))
            }
            LiteralReject::Pass(rest) | LiteralReject::ReadOnly { rest, .. } => {
                self.buffer = rest;
                Action::Need
            }
        }
    }

    fn tag_text(buffer: &[u8]) -> Option<String> {
        let end = buffer.iter().position(u8::is_ascii_whitespace)?;
        Some(String::from_utf8_lossy(&buffer[..end]).into_owned())
    }

    fn fail_line(&mut self, buffer: Vec<u8>) -> Action {
        let Some(nl) = buffer.iter().position(|byte| *byte == b'\n') else {
            self.buffer = buffer;
            return Action::Need;
        };
        let end = if nl > 0 && buffer[nl - 1] == b'\r' {
            nl - 1
        } else {
            nl
        };
        let line = buffer[..end].to_vec();
        self.buffer = buffer[nl + 1..].to_vec();
        self.notes.push(Note::Fail(Fail::Parse));
        Action::Out(reply_line(&line))
    }

    fn dispatch(&mut self, command: &Command<'_>) -> Vec<u8> {
        if let CommandBody::Id { .. } = &command.body {
            return id_reply(&command.tag);
        }
        if is_write(command.body.name()) {
            return wire::no(&command.tag, Some(Code::ReadOnly), "read-only");
        }
        if needs_auth(&command.body) {
            return wire::bad(&command.tag, "not authenticated");
        }
        match &command.body {
            CommandBody::Capability => wire::capability(&command.tag),
            CommandBody::Noop => wire::ok(&command.tag, None, "noop"),
            CommandBody::Logout => self.logout(&command.tag),
            CommandBody::Login { username, password } => {
                self.login(&command.tag, username, password)
            }
            CommandBody::Authenticate {
                mechanism,
                initial_response,
            } => self.authenticate(&command.tag, mechanism, initial_response.as_ref()),
            _ => wire::bad(&command.tag, "command unknown"),
        }
    }

    fn logout(&mut self, tag: &Tag<'_>) -> Vec<u8> {
        self.phase = Phase::Logout;
        self.ready = None;
        self.discard = 0;
        let mut out = wire::bye();
        out.extend(wire::ok(tag, None, "logout"));
        out
    }

    fn login(
        &mut self,
        tag: &Tag<'_>,
        username: &imap_codec::imap_types::core::AString<'_>,
        password: &Secret<imap_codec::imap_types::core::AString<'_>>,
    ) -> Vec<u8> {
        let user_bytes = username.as_ref().to_vec();
        let mut pass = password.declassify().as_ref().to_vec();
        let authed = std::str::from_utf8(&user_bytes).ok().and_then(|user| {
            let password = std::str::from_utf8(&pass).ok()?;
            self.directory.login(user, password).ok().map(authed_of)
        });
        pass.zeroize();
        self.finish_auth(tag.as_ref(), "LOGIN", authed)
    }

    fn authenticate(
        &mut self,
        tag: &Tag<'_>,
        mechanism: &AuthMechanism<'_>,
        initial: Option<&Secret<std::borrow::Cow<'_, [u8]>>>,
    ) -> Vec<u8> {
        let mut initial_bytes = initial.map(|secret| secret.declassify().as_ref().to_vec());
        let out = match mechanism {
            AuthMechanism::Plain => self.start_plain(tag, initial_bytes.as_deref()),
            AuthMechanism::Login => self.start_login(tag, initial_bytes.as_deref()),
            AuthMechanism::OAuthBearer => self.start_bearer(tag, initial_bytes.as_deref()),
            AuthMechanism::XOAuth2 => self.start_xoauth(tag, initial_bytes.as_deref()),
            _ => self.finish_auth(tag.as_ref(), "UNKNOWN", None),
        };
        if let Some(bytes) = initial_bytes.as_mut() {
            bytes.zeroize();
        }
        out
    }

    fn start_plain(&mut self, tag: &Tag<'_>, initial: Option<&[u8]>) -> Vec<u8> {
        if let Some(bytes) = initial {
            let authed = self.directory.plain(bytes).ok().map(authed_of);
            return self.finish_auth(tag.as_ref(), "PLAIN", authed);
        }
        self.phase = Phase::Sasl {
            tag: tag.as_ref().to_string(),
            kind: Kind::Plain,
        };
        wire::continue_empty()
    }

    fn start_bearer(&mut self, tag: &Tag<'_>, initial: Option<&[u8]>) -> Vec<u8> {
        if let Some(bytes) = initial {
            let authed = self.directory.oauthbearer(bytes).ok().map(authed_of);
            return self.finish_auth(tag.as_ref(), "OAUTHBEARER", authed);
        }
        self.phase = Phase::Sasl {
            tag: tag.as_ref().to_string(),
            kind: Kind::Bearer,
        };
        wire::continue_empty()
    }

    fn start_xoauth(&mut self, tag: &Tag<'_>, initial: Option<&[u8]>) -> Vec<u8> {
        if let Some(bytes) = initial {
            let authed = self.directory.xoauth2(bytes).ok().map(authed_of);
            return self.finish_auth(tag.as_ref(), "XOAUTH2", authed);
        }
        self.phase = Phase::Sasl {
            tag: tag.as_ref().to_string(),
            kind: Kind::Xoauth,
        };
        wire::continue_empty()
    }

    fn start_login(&mut self, tag: &Tag<'_>, initial: Option<&[u8]>) -> Vec<u8> {
        if let Some(bytes) = initial {
            return self.login_user(tag.as_ref(), bytes);
        }
        self.phase = Phase::Sasl {
            tag: tag.as_ref().to_string(),
            kind: Kind::User,
        };
        wire::continue_text(peekbox_auth::LOGIN_USER_CHALLENGE)
    }

    fn sasl_ok(&mut self, tag: &str, kind: Kind, data: AuthenticateData<'_>) -> Vec<u8> {
        let AuthenticateData::Continue(secret) = data else {
            return self.finish_auth(tag, kind.mechanism(), None);
        };
        let mut bytes = secret.declassify().as_ref().to_vec();
        let out = match kind {
            Kind::Plain => {
                let authed = self.directory.plain(&bytes).ok().map(authed_of);
                self.finish_auth(tag, "PLAIN", authed)
            }
            Kind::Bearer => {
                let authed = self.directory.oauthbearer(&bytes).ok().map(authed_of);
                self.finish_auth(tag, "OAUTHBEARER", authed)
            }
            Kind::Xoauth => {
                let authed = self.directory.xoauth2(&bytes).ok().map(authed_of);
                self.finish_auth(tag, "XOAUTH2", authed)
            }
            Kind::User => self.login_user(tag, &bytes),
            Kind::Password(user) => {
                let authed = self
                    .directory
                    .login_password(user.as_bytes(), &bytes)
                    .ok()
                    .map(authed_of);
                self.finish_auth(tag, "LOGIN", authed)
            }
        };
        bytes.zeroize();
        out
    }

    fn login_user(&mut self, tag: &str, bytes: &[u8]) -> Vec<u8> {
        match login_username(bytes) {
            Ok(challenge) => {
                self.phase = Phase::Sasl {
                    tag: tag.to_string(),
                    kind: Kind::Password(ZeroBuf::new(bytes.to_vec())),
                };
                wire::continue_text(challenge)
            }
            Err(_) => self.finish_auth(tag, "LOGIN", None),
        }
    }

    fn finish_auth(
        &mut self,
        tag: &str,
        mechanism: &'static str,
        authed: Option<Authed>,
    ) -> Vec<u8> {
        let Some(parsed) = wire::owned_tag(tag) else {
            self.phase = Phase::Command;
            return wire::untagged_bad("command unknown");
        };
        match authed {
            Some(ready) => {
                self.notes.push(Note::Auth {
                    mechanism,
                    ok: true,
                });
                self.ready = Some(ready);
                self.phase = Phase::Done;
                wire::login_ok(&parsed)
            }
            None => self.denied(Some(tag), mechanism),
        }
    }

    fn denied(&mut self, tag: Option<&str>, mechanism: &'static str) -> Vec<u8> {
        self.phase = Phase::Command;
        self.notes.push(Note::Auth {
            mechanism,
            ok: false,
        });
        let Some(tag) = tag.and_then(wire::owned_tag) else {
            return wire::untagged_bad("authentication failed");
        };
        wire::no(&tag, None, "authentication failed")
    }
}

impl Kind {
    fn mechanism(&self) -> &'static str {
        match self {
            Self::Plain => "PLAIN",
            Self::Bearer => "OAUTHBEARER",
            Self::Xoauth => "XOAUTH2",
            Self::User | Self::Password(_) => "LOGIN",
        }
    }
}

fn authed_of(user: &User) -> Authed {
    Authed {
        accounts: user.accounts().to_vec(),
    }
}

fn needs_auth(body: &CommandBody<'_>) -> bool {
    !matches!(
        body,
        CommandBody::Capability
            | CommandBody::Noop
            | CommandBody::Logout
            | CommandBody::Login { .. }
            | CommandBody::Authenticate { .. }
    )
}

#[cfg(test)]
mod tests {
    use imap_codec::imap_types::core::Tag;
    use peekbox_auth::Directory;
    use peekbox_imap::id_reply;

    use super::Gate;

    fn gate() -> Gate {
        let directory = Directory::from_toml(
            "introspection_url = \"http://127.0.0.1:9/introspect\"\n\
             client_id = \"peekbox\"\n\
             client_secret_file = \"/tmp/peekbox-secret\"\n\
             \n\
             [[users]]\n\
             name = \"ada\"\n\
             password_hash = \"hash\"\n\
             accounts = [\"ada\"]\n",
        )
        .expect("directory");
        Gate::new(directory)
    }

    #[test]
    fn login_gate_padded_literal_discards_the_body() {
        let mut padded = gate();
        let mut plain = gate();
        let padded_bad = padded.push(b"A1 LOGIN ada {05+}\r\n");
        let plain_bad = plain.push(b"A1 LOGIN ada {5+}\r\n");
        assert!(padded_bad.len() < 8192, "{}", padded_bad.len());
        assert_eq!(padded_bad, plain_bad);
        let next = String::from_utf8_lossy(&padded.push(b"hello\r\nA3 NOOP\r\n")).into_owned();
        assert!(next.lines().any(|line| line.starts_with("A3 OK")), "{next}");
        assert_eq!(
            next,
            String::from_utf8_lossy(&plain.push(b"hello\r\nA3 NOOP\r\n"))
        );

        let mut append = gate();
        let text = String::from_utf8_lossy(&append.push(b"A1 APPEND INBOX {05+}\r\n")).into_owned();
        assert!(text.contains("A1 NO"), "{text}");
        assert!(text.contains("READ-ONLY"), "{text}");
    }

    #[test]
    fn a_sync_literal_replies_before_the_body_arrives() {
        let mut search = gate();
        let both = String::from_utf8_lossy(&search.push(b"A2 SEARCH TEXT {20}\r\nA3 NOOP\r\n"))
            .into_owned();
        assert!(both.contains("A2 BAD"), "{both}");
        assert!(both.lines().any(|line| line.starts_with("A3 OK")), "{both}");
        let later = String::from_utf8_lossy(&search.push(b"A4 NOOP\r\n")).into_owned();
        assert!(
            later.lines().any(|line| line.starts_with("A4 OK")),
            "{later}"
        );

        let mut append = gate();
        let text = String::from_utf8_lossy(&append.push(b"A2 APPEND INBOX {20}\r\nA3 NOOP\r\n"))
            .into_owned();
        assert!(text.contains("A2 NO"), "{text}");
        assert!(text.contains("READ-ONLY"), "{text}");
        assert!(text.lines().any(|line| line.starts_with("A3 OK")), "{text}");
    }

    #[test]
    fn a_complete_non_sync_literal_is_bad() {
        let mut logged_out = gate();
        let text = String::from_utf8_lossy(
            &logged_out.push(b"A2 SEARCH TEXT {5+}\r\nhello\r\nA3 NOOP\r\n"),
        )
        .into_owned();
        assert!(text.contains("A2 BAD"), "{text}");
        assert!(text.contains("literal"), "{text}");
        assert!(!text.contains("not authenticated"), "{text}");
        assert!(text.lines().any(|line| line.starts_with("A3 OK")), "{text}");
    }

    #[test]
    fn a_rejected_non_sync_body_drops_the_command_crlf() {
        let mut logged_out = gate();
        let bad =
            String::from_utf8_lossy(&logged_out.push(b"A2 SEARCH TEXT {5+}\r\n")).into_owned();
        assert!(bad.contains("A2 BAD"), "{bad}");
        let next = String::from_utf8_lossy(&logged_out.push(b"hello\r\nA3 NOOP\r\n")).into_owned();
        assert!(!next.contains("* BAD"), "{next}");
        assert!(next.lines().any(|line| line.starts_with("A3 OK")), "{next}");
    }

    #[test]
    fn a_non_sync_tail_is_not_a_command() {
        let mut pre = gate();
        let tail =
            String::from_utf8_lossy(&pre.push(b"A1 NOOP {5+}\r\nhelloA2 NOOP\r\n")).into_owned();
        assert!(tail.contains("A1 BAD"), "{tail}");
        assert!(!tail.contains("A2 OK"), "{tail}");
    }

    #[test]
    fn a_later_crlf_closes_the_literal() {
        let mut pre = gate();
        let _ = pre.push(b"A2 SEARCH TEXT {5+}\r\nhello");
        let next = String::from_utf8_lossy(&pre.push(b"\r\nA3 NOOP\r\n")).into_owned();
        assert!(!next.contains("* BAD"), "{next}");
        assert!(next.lines().any(|line| line.starts_with("A3 OK")), "{next}");

        let mut parts = gate();
        let bad = String::from_utf8_lossy(&parts.push(b"A2 SEARCH TEXT {5+}\r\nhel")).into_owned();
        assert!(bad.contains("A2 BAD"), "{bad}");
        let mid = String::from_utf8_lossy(&parts.push(b"lo")).into_owned();
        assert!(!mid.contains("* BAD"), "{mid}");
        let end = String::from_utf8_lossy(&parts.push(b"\r\nA3 NOOP\r\n")).into_owned();
        assert!(!end.contains("* BAD"), "{end}");
        assert!(end.lines().any(|line| line.starts_with("A3 OK")), "{end}");
    }

    #[test]
    fn a_later_literal_header_stays_in_the_command() {
        let mut pre = gate();
        let first =
            String::from_utf8_lossy(&pre.push(b"A1 SEARCH TEXT {5+}\r\nhello")).into_owned();
        assert!(first.contains("A1 BAD"), "{first}");
        let next =
            String::from_utf8_lossy(&pre.push(b" TEXT {5+}\r\nworld\r\nA3 NOOP\r\n")).into_owned();
        assert!(!next.contains("world"), "{next}");
        assert!(next.lines().any(|line| line.starts_with("A3 OK")), "{next}");
        let later = String::from_utf8_lossy(&pre.push(b"A4 NOOP\r\n")).into_owned();
        assert!(
            later.lines().any(|line| line.starts_with("A4 OK")),
            "{later}"
        );
    }

    #[test]
    fn a_failed_sasl_line_keeps_the_next_command() {
        let mut logged_out = gate();
        let start =
            String::from_utf8_lossy(&logged_out.push(b"A1 AUTHENTICATE PLAIN\r\n")).into_owned();
        assert!(start.contains('+'), "{start}");
        let next = String::from_utf8_lossy(&logged_out.push(b"!!!!\r\nA2 NOOP\r\n")).into_owned();
        assert!(next.contains("A1 NO"), "{next}");
        assert!(next.lines().any(|line| line.starts_with("A2 OK")), "{next}");
    }

    #[test]
    fn id_before_login_matches_the_post_login_reply() {
        let tag = Tag::try_from("A1".to_string()).expect("tag");
        let want = id_reply(&tag);
        let mut pre = gate();
        let got = pre.push(b"A1 ID NIL\r\n");
        let text = String::from_utf8_lossy(&got);
        assert!(!text.contains("not authenticated"), "{text}");
        assert_eq!(got, want);
    }
}
