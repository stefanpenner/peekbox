//! `GET /metrics`. One request per connection. The body is the registry text.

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
            let body = metrics.render();
            async move {
                let _ = one(socket, &body).await;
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

async fn one(mut socket: TcpStream, body: &str) -> std::io::Result<()> {
    let head = read_head(&mut socket).await.unwrap_or_default();
    let response = if is_metrics(&head) {
        metrics_response(body)
    } else {
        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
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

fn is_metrics(buf: &[u8]) -> bool {
    let Some(end) = buf.windows(4).position(|window| window == b"\r\n\r\n") else {
        return false;
    };
    let Ok(head) = std::str::from_utf8(&buf[..end]) else {
        return false;
    };
    let mut parts = head.lines().next().unwrap_or("").split(' ');
    parts.next() == Some("GET") && parts.next() == Some("/metrics")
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
}
