//! `GET /metrics`. One request per connection. The body is the registry text.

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
    loop {
        let accepted = tokio::select! {
            biased;
            _ = stop.changed() => break,
            result = listener.accept() => result,
        };
        let Ok((socket, _)) = accepted else {
            break;
        };
        let body = metrics.render();
        let _ = one(socket, &body).await;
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
