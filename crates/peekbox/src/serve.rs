//! Accept a socket, check auth, then run one read-only session.

use std::future::Future;
use std::sync::Arc;
use std::time::Instant;

use peekbox_imap::{literal_reject, LiteralReject, Session};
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
    pull_accepts(
        || {
            let listener = &listener;
            async move { listener.accept().await.map(|(tcp, _)| tcp) }
        },
        &mut stop,
        "tls",
        |tcp| {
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
        },
    )
    .await;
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
    pull_accepts(
        || {
            let listener = &listener;
            async move { listener.accept().await.map(|(tcp, _)| tcp) }
        },
        &mut stop,
        "plain",
        |tcp| {
            let settings = settings.clone();
            let store = store.clone();
            let metrics = Arc::clone(&metrics);
            tokio::spawn(async move {
                let _open = Open::new(&metrics);
                run_plain(tcp, settings, store, metrics).await;
            });
        },
    )
    .await;
}

async fn pull_accepts<F, Fut>(
    mut accept: F,
    stop: &mut watch::Receiver<bool>,
    kind: &str,
    mut spawn: impl FnMut(TcpStream),
) where
    F: FnMut() -> Fut,
    Fut: Future<Output = std::io::Result<TcpStream>>,
{
    loop {
        let accepted = tokio::select! {
            biased;
            _ = stop.changed() => break,
            result = accept() => result,
        };
        match accepted {
            Ok(tcp) => spawn(tcp),
            Err(err) => {
                tracing::warn!(error = %err, listener = kind, "accept failed");
                // A ready error would spin this task. Yield so other tasks can run.
                tokio::task::yield_now().await;
            }
        }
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
        let started = Instant::now();
        let out = session.push(&bytes);
        let seconds = started.elapsed().as_secs_f64();
        for name in session.command_names() {
            metrics.observe_command(name, &account, seconds);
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

fn note_store(metrics: &Metrics, out: &[u8], account: &str) {
    if store_reply(out) {
        metrics.record_error(MetricError::Store, account);
    }
}

fn store_reply(out: &[u8]) -> bool {
    let mut start = 0;
    let mut index = 0;
    while index < out.len() {
        if out[index] == b'{' {
            if let Some(end) = accepted_body_end(out, index) {
                if end > out.len() {
                    return false;
                }
                index = end;
                start = end;
                continue;
            }
        }
        if out[index] == b'\n' {
            if line_is_store(&out[start..index]) {
                return true;
            }
            index += 1;
            start = index;
            continue;
        }
        index += 1;
    }
    start < out.len() && line_is_store(&out[start..])
}

fn line_is_store(line: &[u8]) -> bool {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    line.ends_with(b" NO store")
}

/// Low 32 bits are the body length. Bit 32 means the command CRLF is still due.
const CRLF_DUE: usize = 1 << 32;

fn accepted_body_end(out: &[u8], start: usize) -> Option<usize> {
    let tail = &out[start..];
    if tail.first() != Some(&b'{') {
        return None;
    }
    let nl = tail.iter().position(|byte| *byte == b'\n')?;
    let header = &tail[..=nl];
    let len = accepted_len(header)?;
    start.checked_add(header.len())?.checked_add(len)
}

fn accepted_len(header: &[u8]) -> Option<usize> {
    if !header.ends_with(b"}\r\n") {
        return None;
    }
    let (rest, discard) = open_reject(header.to_vec())?;
    if !rest.is_empty() {
        return None;
    }
    let due = if discard == 0 {
        let (again, due) = open_reject(non_sync_form(header)?)?;
        if !again.is_empty() {
            return None;
        }
        due
    } else {
        discard
    };
    body_len(due)
}

fn open_reject(buffer: Vec<u8>) -> Option<(Vec<u8>, usize)> {
    match literal_reject(buffer, 0) {
        LiteralReject::Bad { rest, discard } | LiteralReject::ReadOnly { rest, discard } => {
            Some((rest, discard))
        }
        LiteralReject::Pass(_) | LiteralReject::Need { .. } => None,
    }
}

fn non_sync_form(header: &[u8]) -> Option<Vec<u8>> {
    let at = header.len().checked_sub(3)?;
    let (prefix, close) = header.split_at_checked(at)?;
    if close != b"}\r\n" {
        return None;
    }
    let mut flipped = Vec::with_capacity(header.len() + 1);
    flipped.extend_from_slice(prefix);
    flipped.push(b'+');
    flipped.extend_from_slice(close);
    Some(flipped)
}

fn body_len(discard: usize) -> Option<usize> {
    if discard & CRLF_DUE == 0 {
        return None;
    }
    Some(discard & (CRLF_DUE - 1))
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
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    use peekbox_imap::Session;
    use peekbox_metrics::Metrics;
    use peekbox_store::MemoryStore;
    use tokio::net::TcpListener;

    use super::{note_store, off_runtime, pull_accepts, push_session};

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

    #[tokio::test]
    async fn one_accept_error_does_not_stop_the_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let (stop_tx, mut stop_rx) = tokio::sync::watch::channel(false);
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_task = Arc::clone(&calls);
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_task = Arc::clone(&hits);
        let task = tokio::spawn(async move {
            pull_accepts(
                || {
                    let calls_task = Arc::clone(&calls_task);
                    let listener = &listener;
                    async move {
                        if calls_task.fetch_add(1, Ordering::SeqCst) == 0 {
                            return Err(std::io::Error::from(
                                std::io::ErrorKind::ConnectionAborted,
                            ));
                        }
                        listener.accept().await.map(|(tcp, _)| tcp)
                    }
                },
                &mut stop_rx,
                "tls",
                |_| {
                    hits_task.fetch_add(1, Ordering::SeqCst);
                },
            )
            .await;
        });
        let _client = tokio::net::TcpStream::connect(addr).await.expect("connect");
        let wait = async {
            while hits.load(Ordering::SeqCst) == 0 {
                tokio::task::yield_now().await;
            }
        };
        tokio::time::timeout(Duration::from_secs(2), wait)
            .await
            .expect("accept error stopped the listener");
        let _ = stop_tx.send(true);
        tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("stop")
            .expect("join");
        assert!(calls.load(Ordering::SeqCst) >= 2);
    }

    #[tokio::test]
    async fn stop_ends_the_accept_loop() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let (stop_tx, mut stop_rx) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(async move {
            pull_accepts(
                || {
                    let listener = &listener;
                    async move { listener.accept().await.map(|(tcp, _)| tcp) }
                },
                &mut stop_rx,
                "plain",
                |_| {},
            )
            .await;
        });
        stop_tx.send(true).expect("stop");
        tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("stop")
            .expect("join");
    }

    #[tokio::test]
    async fn push_records_each_pipelined_command() {
        let metrics = Arc::new(Metrics::new());
        let session = Session::authenticated(MemoryStore::new(""), vec!["ada".to_owned()]);
        let (_session, _out) = push_session(
            session,
            b"A1 NOOP\r\nA2 CAPABILITY\r\n".to_vec(),
            Arc::clone(&metrics),
            "ada".to_owned(),
        )
        .await
        .expect("push");
        let text = metrics.render();
        assert_eq!(command_count(&text, "NOOP"), 1, "{text}");
        assert_eq!(command_count(&text, "CAPABILITY"), 1, "{text}");
    }

    #[tokio::test]
    async fn push_records_a_split_command() {
        let metrics = Arc::new(Metrics::new());
        let session = Session::authenticated(MemoryStore::new(""), vec!["ada".to_owned()]);
        let (session, _) = push_session(
            session,
            b"A1 NOO".to_vec(),
            Arc::clone(&metrics),
            "ada".to_owned(),
        )
        .await
        .expect("push");
        assert_eq!(command_count(&metrics.render(), "NOOP"), 0);
        let (session, _) = push_session(
            session,
            b"P\r\nA2 CAPABILITY\r\n".to_vec(),
            Arc::clone(&metrics),
            "ada".to_owned(),
        )
        .await
        .expect("push");
        let text = metrics.render();
        assert_eq!(command_count(&text, "NOOP"), 1, "{text}");
        assert_eq!(command_count(&text, "CAPABILITY"), 1, "{text}");
        let _ = session;
    }

    #[tokio::test]
    async fn a_large_literal_does_not_rename_the_next_command() {
        let metrics = Arc::new(Metrics::new());
        let session = Session::authenticated(MemoryStore::new(""), vec!["ada".to_owned()]);
        let limit = 128 * 1024;
        let literal = limit + 1;
        let mut head = format!("A1 SEARCH TEXT {{{literal}+}}\r\n").into_bytes();
        head.push(b'x');
        let (session, _) = push_session(
            session,
            head.clone(),
            Arc::clone(&metrics),
            "ada".to_owned(),
        )
        .await
        .expect("push");
        let mut body = b"A9 CAPABILITY\r\n".to_vec();
        body.resize(limit - head.len() + 1, b'x');
        let (session, _) = push_session(session, body, Arc::clone(&metrics), "ada".to_owned())
            .await
            .expect("push");
        let sent = 1 + (limit - head.len() + 1);
        let mut tail = vec![b'y'; literal - sent];
        tail.extend_from_slice(b"\r\nA2 NOOP\r\n");
        let (_session, _) = push_session(session, tail, Arc::clone(&metrics), "ada".to_owned())
            .await
            .expect("push");
        let text = metrics.render();
        assert_eq!(command_count(&text, "NOOP"), 1, "{text}");
        assert_eq!(command_count(&text, "CAPABILITY"), 0, "{text}");
    }

    #[test]
    fn note_store_ignores_a_body_line() {
        let metrics = Metrics::new();
        let body = b"x {1}\r\nY NO store\r\n";
        let mut out = format!("* 1 FETCH (BODY[] {{{}}}\r\n", body.len()).into_bytes();
        out.extend_from_slice(body);
        out.extend_from_slice(b")\r\nA1 OK fetch\r\n");
        note_store(&metrics, &out, "ada");
        let text = metrics.render();
        assert!(!text.contains("type=\"store\""), "{text}");
    }

    #[test]
    fn note_store_counts_a_server_reply() {
        let metrics = Metrics::new();
        note_store(&metrics, b"* NO store\r\nA1 NO store\r\n", "ada");
        let text = metrics.render();
        assert!(
            text.contains("peekbox_errors_total{type=\"store\",account=\"ada\"} 1\n"),
            "{text}"
        );
    }

    #[test]
    fn note_store_counts_a_reply_after_a_body() {
        let metrics = Metrics::new();
        let body = b"A1 NO store\r\n";
        let mut out = format!("* 1 FETCH (BODY[] {{{}}}\r\n", body.len()).into_bytes();
        out.extend_from_slice(body);
        out.extend_from_slice(b")\r\nA2 NO store\r\n");
        note_store(&metrics, &out, "ada");
        let text = metrics.render();
        assert!(
            text.contains("peekbox_errors_total{type=\"store\",account=\"ada\"} 1\n"),
            "{text}"
        );
    }

    #[test]
    fn a_length_past_u32_does_not_hide_a_store_reply() {
        let metrics = Metrics::new();
        let mut out = b"* 1 FETCH {4294967296}\r\n".to_vec();
        out.extend_from_slice(b"A1 NO store\r\n");
        note_store(&metrics, &out, "ada");
        let text = metrics.render();
        assert!(
            text.contains("peekbox_errors_total{type=\"store\",account=\"ada\"} 1\n"),
            "{text}"
        );
    }

    fn command_count(text: &str, name: &str) -> i64 {
        let key = format!("command=\"{name}\"");
        text.lines()
            .find(|line| line.contains("_count{") && line.contains(&key))
            .and_then(|line| line.rsplit(' ').next())
            .and_then(|value| value.parse().ok())
            .unwrap_or(0)
    }
}
