//! `GET /metrics`, `GET /readyz`, and `GET /livez`.
//! One request per connection.
//! `/livez` does not read the store.

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use peekbox_metrics::Metrics;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

const MAX_HEAD: usize = 8 * 1024;
const READ_WAIT: Duration = Duration::from_secs(2);

pub(crate) async fn run(
    listener: TcpListener,
    metrics: Arc<Metrics>,
    mut stop: watch::Receiver<bool>,
) {
    accept_metrics(
        || {
            let listener = &listener;
            async move { listener.accept().await.map(|(socket, _)| socket) }
        },
        &mut stop,
        |socket| {
            let metrics = Arc::clone(&metrics);
            async move {
                let _ = one(socket, &metrics).await;
            }
        },
    )
    .await;
}

async fn accept_metrics<F, Fut, H, HFut>(
    mut accept: F,
    stop: &mut watch::Receiver<bool>,
    mut handle: H,
) where
    F: FnMut() -> Fut,
    Fut: Future<Output = std::io::Result<TcpStream>>,
    H: FnMut(TcpStream) -> HFut,
    HFut: Future<Output = ()>,
{
    loop {
        let accepted = tokio::select! {
            biased;
            _ = stop.changed() => break,
            result = accept() => result,
        };
        match accepted {
            Ok(socket) => handle(socket).await,
            Err(err) => {
                tracing::warn!(error = %err, listener = "metrics", "accept failed");
                // A ready error would spin this task. Yield so other tasks can run.
                tokio::task::yield_now().await;
            }
        }
    }
}

async fn one(mut socket: TcpStream, metrics: &Metrics) -> std::io::Result<()> {
    let head = read_head(&mut socket).await.unwrap_or_default();
    let response = match route(&head) {
        Route::Metrics => metrics_response(&metrics.render()),
        Route::Ready => ready_response(metrics.store_up() == 1),
        Route::Live => live_response(),
        Route::Miss => not_found(),
    };
    socket.write_all(&response).await?;
    socket.flush().await?;
    let _ = socket.shutdown().await;
    Ok(())
}

async fn read_head(socket: &mut TcpStream) -> std::io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    let mut tmp = [0_u8; 1024];
    let deadline = Instant::now() + READ_WAIT;
    loop {
        if buf.windows(4).any(|window| window == b"\r\n\r\n") || buf.len() >= MAX_HEAD {
            break;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        let read = tokio::time::timeout(left, socket.read(&mut tmp)).await;
        match read {
            Err(_) | Ok(Ok(0) | Err(_)) => break,
            Ok(Ok(size)) => buf.extend_from_slice(&tmp[..size]),
        }
    }
    Ok(buf)
}

enum Route {
    Metrics,
    Ready,
    Live,
    Miss,
}

fn route(buf: &[u8]) -> Route {
    let Some(end) = buf.windows(4).position(|window| window == b"\r\n\r\n") else {
        return Route::Miss;
    };
    let Ok(head) = std::str::from_utf8(&buf[..end]) else {
        return Route::Miss;
    };
    let mut parts = head.lines().next().unwrap_or("").split(' ');
    if parts.next() != Some("GET") {
        return Route::Miss;
    }
    match parts.next() {
        Some("/metrics") => Route::Metrics,
        Some("/readyz") => Route::Ready,
        Some("/livez") => Route::Live,
        _ => Route::Miss,
    }
}

fn ready_response(up: bool) -> Vec<u8> {
    if up {
        plain("200 OK", "ready\n")
    } else {
        plain("503 Service Unavailable", "not ready\n")
    }
}

fn live_response() -> Vec<u8> {
    plain("200 OK", "ok\n")
}

fn plain(status: &str, body: &str) -> Vec<u8> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let mut out = head.into_bytes();
    out.extend_from_slice(body.as_bytes());
    out
}

fn not_found() -> Vec<u8> {
    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
}

fn metrics_response(body: &str) -> Vec<u8> {
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain; version=0.0.4; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let mut out = head.into_bytes();
    out.extend_from_slice(body.as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::accept_metrics;

    #[tokio::test]
    async fn one_accept_error_does_not_stop_the_metrics_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let (stop_tx, mut stop_rx) = tokio::sync::watch::channel(false);
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_task = Arc::clone(&calls);
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_task = Arc::clone(&hits);
        let task = tokio::spawn(async move {
            accept_metrics(
                || {
                    let calls_task = Arc::clone(&calls_task);
                    let listener = &listener;
                    async move {
                        if calls_task.fetch_add(1, Ordering::SeqCst) == 0 {
                            return Err(std::io::Error::from(
                                std::io::ErrorKind::ConnectionAborted,
                            ));
                        }
                        listener.accept().await.map(|(socket, _)| socket)
                    }
                },
                &mut stop_rx,
                |_| {
                    hits_task.fetch_add(1, Ordering::SeqCst);
                    async {}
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
            .expect("accept error stopped the metrics listener");
        let _ = stop_tx.send(true);
        tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("stop")
            .expect("join");
        assert!(calls.load(Ordering::SeqCst) >= 2);
    }

    #[tokio::test]
    async fn readyz_is_503_until_auth_and_one_list() {
        let metrics = Arc::new(peekbox_metrics::Metrics::new());
        let (addr, stop, task) = spawn_metrics(Arc::clone(&metrics)).await;

        let down = exchange(addr, "/readyz").await;
        assert!(down.starts_with("HTTP/1.1 503 "), "{down}");
        assert!(down.ends_with("not ready\n"), "{down}");
        assert!(
            down.contains("Content-Type: text/plain; charset=utf-8\r\n"),
            "{down}"
        );

        let live = exchange(addr, "/livez").await;
        assert!(live.starts_with("HTTP/1.1 200 "), "{live}");
        assert!(live.ends_with("ok\n"), "{live}");

        let text = exchange(addr, "/metrics").await;
        assert!(text.starts_with("HTTP/1.1 200 "), "{text}");
        assert!(text.contains("peekbox_store_up 0\n"), "{text}");

        metrics.note_auth_ok();
        let auth_only = exchange(addr, "/readyz").await;
        assert!(auth_only.starts_with("HTTP/1.1 503 "), "{auth_only}");

        metrics.note_mailbox_list();
        let up = exchange(addr, "/readyz").await;
        assert!(up.starts_with("HTTP/1.1 200 "), "{up}");
        assert!(up.ends_with("ready\n"), "{up}");
        let listed = exchange(addr, "/metrics").await;
        assert!(listed.contains("peekbox_store_up 1\n"), "{listed}");
        let still_live = exchange(addr, "/livez").await;
        assert!(still_live.starts_with("HTTP/1.1 200 "), "{still_live}");
        assert!(still_live.ends_with("ok\n"), "{still_live}");

        let missing = exchange(addr, "/other").await;
        assert!(missing.starts_with("HTTP/1.1 404 "), "{missing}");

        let _ = stop.send(true);
        tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("stop")
            .expect("join");
    }

    #[tokio::test]
    async fn livez_is_200_before_the_store_is_up() {
        let metrics = Arc::new(peekbox_metrics::Metrics::new());
        assert_eq!(metrics.store_up(), 0);
        let (addr, stop, task) = spawn_metrics(metrics).await;
        let live = exchange(addr, "/livez").await;
        assert!(live.starts_with("HTTP/1.1 200 "), "{live}");
        assert!(live.ends_with("ok\n"), "{live}");
        assert!(!live.contains("peekbox_"), "{live}");
        let _ = stop.send(true);
        tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("stop")
            .expect("join");
    }

    async fn spawn_metrics(
        metrics: Arc<peekbox_metrics::Metrics>,
    ) -> (
        std::net::SocketAddr,
        tokio::sync::watch::Sender<bool>,
        tokio::task::JoinHandle<()>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let (stop, stop_rx) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(super::run(listener, metrics, stop_rx));
        (addr, stop, task)
    }

    async fn exchange(addr: std::net::SocketAddr, path: &str) -> String {
        let mut socket = tokio::net::TcpStream::connect(addr).await.expect("connect");
        let request =
            format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        socket.write_all(request.as_bytes()).await.expect("write");
        let mut buf = Vec::new();
        tokio::time::timeout(Duration::from_secs(2), socket.read_to_end(&mut buf))
            .await
            .expect("read")
            .expect("body");
        String::from_utf8(buf).expect("utf8")
    }
}
