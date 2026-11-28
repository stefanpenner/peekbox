//! Accept a socket, check auth, then run one read-only session.

use std::sync::Arc;
use std::time::Instant;

use imap_codec::decode::Decoder;
use imap_codec::CommandCodec;
use peekbox_imap::Session;
use peekbox_metrics::{ErrorKind as MetricError, Metrics};
use peekbox_store::ReadStore;
use rustls::ServerConfig;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio_rustls::TlsAcceptor;

use crate::config::Settings;
use crate::error::Error;
use crate::gate::{Authed, Fail, Gate, Note};
use crate::http;
use crate::store::Metered;
use crate::tls::install_crypto;

/// Bound listeners. Drop stops the accept loops.
#[must_use]
pub struct Bound {
    tls_addr: std::net::SocketAddr,
    metrics_addr: std::net::SocketAddr,
    plain_addr: Option<std::net::SocketAddr>,
    stop: watch::Sender<bool>,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Bound {
    /// TLS address. A test bind uses port 0, so this is the real port.
    #[must_use]
    pub const fn tls_addr(&self) -> std::net::SocketAddr {
        self.tls_addr
    }

    /// Metrics address.
    #[must_use]
    pub const fn metrics_addr(&self) -> std::net::SocketAddr {
        self.metrics_addr
    }

    /// Plain address, when the config asked for one.
    #[must_use]
    pub const fn plain_addr(&self) -> Option<std::net::SocketAddr> {
        self.plain_addr
    }
}

impl Drop for Bound {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// Listen for TLS IMAP, optional plain IMAP, and `/metrics`.
///
/// # Errors
///
/// [`Error::bind`] when a listener cannot bind.
pub async fn serve<S>(settings: Settings, tls: Arc<ServerConfig>, store: S) -> Result<Bound, Error>
where
    S: ReadStore + Clone + Send + Sync + 'static,
{
    install_crypto();
    let metrics = Arc::new(Metrics::new());
    let store = Metered::new(store, Arc::clone(&metrics));
    let (stop, stop_rx) = watch::channel(false);

    let tls_listener = TcpListener::bind(settings.listen())
        .await
        .map_err(|_| Error::bind())?;
    let tls_addr = tls_listener.local_addr().map_err(|_| Error::bind())?;
    let metrics_listener = TcpListener::bind(settings.metrics())
        .await
        .map_err(|_| Error::bind())?;
    let metrics_addr = metrics_listener.local_addr().map_err(|_| Error::bind())?;
    let plain = match settings.plain() {
        Some(addr) => {
            let listener = TcpListener::bind(addr).await.map_err(|_| Error::bind())?;
            let local = listener.local_addr().map_err(|_| Error::bind())?;
            Some((listener, local))
        }
        None => None,
    };
    let plain_addr = plain.as_ref().map(|(_, addr)| *addr);

    let mut tasks = Vec::new();
    tasks.push(tokio::spawn(http::run(
        metrics_listener,
        Arc::clone(&metrics),
        stop_rx.clone(),
    )));
    tasks.push(tokio::spawn(accept_tls(
        tls_listener,
        tls,
        settings.clone(),
        store.clone(),
        Arc::clone(&metrics),
        stop_rx.clone(),
    )));
    if let Some((listener, _)) = plain {
        tasks.push(tokio::spawn(accept_plain(
            listener,
            settings,
            store,
            Arc::clone(&metrics),
            stop_rx,
        )));
    }

    Ok(Bound {
        tls_addr,
        metrics_addr,
        plain_addr,
        stop,
        tasks,
    })
}

async fn accept_tls<S>(
    listener: TcpListener,
    tls: Arc<ServerConfig>,
    settings: Settings,
    store: S,
    metrics: Arc<Metrics>,
    mut stop: watch::Receiver<bool>,
) where
    S: ReadStore + Clone + Send + Sync + 'static,
{
    let acceptor = TlsAcceptor::from(tls);
    loop {
        let accepted = tokio::select! {
            biased;
            _ = stop.changed() => break,
            result = listener.accept() => result,
        };
        let Ok((tcp, _)) = accepted else {
            break;
        };
        let acceptor = acceptor.clone();
        let settings = settings.clone();
        let store = store.clone();
        let metrics = Arc::clone(&metrics);
        tokio::spawn(async move {
            if let Ok(stream) = acceptor.accept(tcp).await {
                let _open = Open::new(&metrics);
                run_tls(stream, settings, store, metrics).await;
            } else {
                metrics.record_error(MetricError::Tls, "");
                tracing::warn!("tls handshake failed");
            }
        });
    }
}

async fn accept_plain<S>(
    listener: TcpListener,
    settings: Settings,
    store: S,
    metrics: Arc<Metrics>,
    mut stop: watch::Receiver<bool>,
) where
    S: ReadStore + Clone + Send + Sync + 'static,
{
    loop {
        let accepted = tokio::select! {
            biased;
            _ = stop.changed() => break,
            result = listener.accept() => result,
        };
        let Ok((tcp, _)) = accepted else {
            break;
        };
        let settings = settings.clone();
        let store = store.clone();
        let metrics = Arc::clone(&metrics);
        tokio::spawn(async move {
            let _open = Open::new(&metrics);
            run_plain(tcp, settings, store, metrics).await;
        });
    }
}

async fn run_tls<IO, S>(mut io: IO, settings: Settings, store: S, metrics: Arc<Metrics>)
where
    IO: AsyncRead + AsyncWrite + Unpin,
    S: ReadStore + Send + 'static,
{
    let gate = Gate::new(settings.directory().clone());
    if !send(&mut io, &Gate::greeting()).await {
        return;
    }
    let Some((user, pending)) = authorize(&mut io, gate, &metrics, settings.idle_poll()).await
    else {
        return;
    };
    let account = user.accounts.first().cloned().unwrap_or_default();
    let mut session = Session::authenticated(store, user.accounts);
    session.set_max_pin_secs(settings.max_pin_secs());
    if !pending.is_empty() {
        let Some((next, out)) =
            push_session(session, pending, Arc::clone(&metrics), account.clone()).await
        else {
            metrics.record_error(MetricError::Protocol, &account);
            return;
        };
        session = next;
        if !out.is_empty() && !send(&mut io, &out).await {
            return;
        }
    }
    session_loop(&mut io, session, metrics, account, settings.idle_poll()).await;
}

async fn run_plain<S>(mut io: TcpStream, settings: Settings, store: S, metrics: Arc<Metrics>)
where
    S: ReadStore + Send + 'static,
{
    let mut session = Session::plain(store, Vec::new());
    session.set_max_pin_secs(settings.max_pin_secs());
    if !send(&mut io, &session.greeting()).await {
        return;
    }
    session_loop(
        &mut io,
        session,
        metrics,
        String::new(),
        settings.idle_poll(),
    )
    .await;
}

async fn authorize<IO>(
    io: &mut IO,
    mut gate: Gate,
    metrics: &Arc<Metrics>,
    poll: std::time::Duration,
) -> Option<(Authed, Vec<u8>)>
where
    IO: AsyncRead + AsyncWrite + Unpin,
{
    let mut buf = [0_u8; 4096];
    loop {
        if gate.logged_out() {
            return None;
        }
        match read_chunk(io, &mut buf, poll).await {
            Chunk::Timeout => {}
            Chunk::Eof | Chunk::Err => return None,
            Chunk::Data(size) => {
                let bytes = buf[..size].to_vec();
                let stepped = off_runtime(move || {
                    let out = gate.push(&bytes);
                    let notes = gate.drain_notes();
                    let account = gate.account_label();
                    let user = gate.take_authed();
                    let pending = if user.is_some() {
                        gate.take_pending()
                    } else {
                        Vec::new()
                    };
                    let done = gate.logged_out();
                    (gate, out, notes, account, user, pending, done)
                })
                .await?;
                let (next, out, notes, account, user, pending, done) = stepped;
                gate = next;
                apply(metrics, &notes, &account);
                if !out.is_empty() && !send(io, &out).await {
                    return None;
                }
                if let Some(user) = user {
                    return Some((user, pending));
                }
                if done {
                    return None;
                }
            }
        }
    }
}

async fn session_loop<IO, S>(
    io: &mut IO,
    mut session: Session<S>,
    metrics: Arc<Metrics>,
    account: String,
    poll: std::time::Duration,
) where
    IO: AsyncRead + AsyncWrite + Unpin,
    S: ReadStore + Send + 'static,
{
    let mut buf = [0_u8; 4096];
    loop {
        if session.logged_out() {
            break;
        }
        match read_chunk(io, &mut buf, poll).await {
            Chunk::Eof => break,
            Chunk::Err => {
                metrics.record_error(MetricError::Protocol, &account);
                break;
            }
            Chunk::Timeout => {
                let was_out = session.logged_out();
                let Some((next, out)) =
                    poll_session(session, Arc::clone(&metrics), account.clone()).await
                else {
                    metrics.record_error(MetricError::Protocol, &account);
                    break;
                };
                session = next;
                if !was_out && session.logged_out() {
                    tracing::info!("idle pin ended");
                }
                if !out.is_empty() && !send(io, &out).await {
                    break;
                }
            }
            Chunk::Data(size) => {
                let bytes = buf[..size].to_vec();
                let Some((next, out)) =
                    push_session(session, bytes, Arc::clone(&metrics), account.clone()).await
                else {
                    metrics.record_error(MetricError::Protocol, &account);
                    break;
                };
                session = next;
                if !out.is_empty() && !send(io, &out).await {
                    break;
                }
            }
        }
    }
}

async fn push_session<S>(
    mut session: Session<S>,
    bytes: Vec<u8>,
    metrics: Arc<Metrics>,
    account: String,
) -> Option<(Session<S>, Vec<u8>)>
where
    S: ReadStore + Send + 'static,
{
    off_runtime(move || {
        let name = command_name(&bytes);
        let started = Instant::now();
        let out = session.push(&bytes);
        if let Some(name) = name {
            metrics.observe_command(name, &account, started.elapsed().as_secs_f64());
        }
        note_store(&metrics, &out, &account);
        (session, out)
    })
    .await
}

async fn poll_session<S>(
    mut session: Session<S>,
    metrics: Arc<Metrics>,
    account: String,
) -> Option<(Session<S>, Vec<u8>)>
where
    S: ReadStore + Send + 'static,
{
    off_runtime(move || {
        let out = session.poll_idle();
        note_store(&metrics, &out, &account);
        (session, out)
    })
    .await
}

/// `S3Store` calls `Runtime::block_on`. A Tokio context makes that panic.
/// One bare thread does the work. The socket waits on the result.
async fn off_runtime<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("peekbox-store".to_owned())
        .spawn(move || {
            let _ = tx.send(work());
        })
        .ok()?;
    rx.await.ok()
}

fn apply(metrics: &Metrics, notes: &[Note], account: &str) {
    for note in notes {
        match *note {
            Note::Auth { mechanism, ok } => {
                let result = if ok { "ok" } else { "denied" };
                let label = if ok { account } else { "" };
                metrics.record_auth(mechanism, result, label);
                if ok {
                    tracing::info!(mechanism, result = "ok", "auth");
                } else {
                    metrics.record_error(MetricError::Auth, "");
                    tracing::info!(mechanism, result = "denied", "auth");
                }
            }
            Note::Command { name, seconds } => {
                let label = if account.is_empty() { "" } else { account };
                metrics.observe_command(name, label, seconds);
            }
            Note::Fail(Fail::Parse) => metrics.record_error(MetricError::Parse, ""),
            Note::Fail(Fail::Protocol) => metrics.record_error(MetricError::Protocol, ""),
        }
    }
}

fn command_name(bytes: &[u8]) -> Option<&'static str> {
    let Ok((_, command)) = CommandCodec::new().decode(bytes) else {
        return None;
    };
    Some(command.body.name())
}

fn note_store(metrics: &Metrics, out: &[u8], account: &str) {
    let hit = out.split(|byte| *byte == b'\n').any(|line| {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        line.ends_with(b" NO store")
    });
    if hit {
        metrics.record_error(MetricError::Store, account);
    }
}

enum Chunk {
    Eof,
    Err,
    Timeout,
    Data(usize),
}

async fn read_chunk<IO>(io: &mut IO, buf: &mut [u8], poll: std::time::Duration) -> Chunk
where
    IO: AsyncRead + Unpin,
{
    match tokio::time::timeout(poll, io.read(buf)).await {
        Err(_) => Chunk::Timeout,
        Ok(Ok(0)) => Chunk::Eof,
        Ok(Ok(size)) => Chunk::Data(size),
        Ok(Err(_)) => Chunk::Err,
    }
}

async fn send<IO>(io: &mut IO, bytes: &[u8]) -> bool
where
    IO: AsyncWrite + Unpin,
{
    if bytes.is_empty() {
        return true;
    }
    io.write_all(bytes).await.is_ok() && io.flush().await.is_ok()
}

struct Open(Arc<Metrics>);

impl Open {
    fn new(metrics: &Arc<Metrics>) -> Self {
        metrics.inc_connections();
        Self(Arc::clone(metrics))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.0.dec_connections();
    }
}

#[cfg(test)]
mod tests {
    use super::off_runtime;

    #[tokio::test]
    async fn store_work_can_block_on() {
        let value = off_runtime(|| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .expect("runtime");
            runtime.block_on(async { 7 })
        })
        .await;
        assert_eq!(value, Some(7));
    }
}
