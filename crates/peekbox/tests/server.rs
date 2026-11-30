//! The server listens, checks auth, and serves one snapshot.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use argon2::password_hash::PasswordHasher;
use argon2::{Algorithm, Argon2, Params, Version};
use base64ct::{Base64, Encoding};
use peekbox::{serve, server_config, Directory, Settings};
use peekbox_store::{
    read_mailbox, CommitStore, JmapState, MailIn, MailboxRole, MailboxRow, MemoryStore, Policy,
};
use rcgen::{generate_simple_self_signed, CertifiedKey};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use rustls::{ClientConfig, RootCertStore};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;
use tokio_rustls::TlsConnector;

const DATE: &str = "2026-11-27T00:00:00Z";
const RAW: &[u8] = b"From: Ada <ada@example.com>\r\nSubject: Hello\r\n\r\nBody text\r\n";

struct Boot {
    bound: peekbox::Bound,
    client: Arc<ClientConfig>,
    password: String,
    uid: u32,
}

#[tokio::test]
async fn login_select_fetch_and_reject_write() {
    let _logs = log_sink();
    let boot = boot(
        local_directory("http://127.0.0.1:9/introspect"),
        30,
        86_400,
        true,
    )
    .await;
    let mut io = tls_connect(boot.bound.tls_addr(), Arc::clone(&boot.client)).await;
    let greeting = read_until(&mut io, "\r\n").await;
    assert!(greeting.contains("peekbox ready"), "{greeting}");
    assert!(greeting.contains("AUTH=PLAIN"), "{greeting}");
    assert!(!greeting.contains("LOGINDISABLED"), "{greeting}");
    let script = format!(
        "A1 LOGIN ada \"{}\"\r\nA2 SELECT INBOX\r\nA3 FETCH 1 (UID)\r\nA4 STORE 1 +FLAGS (\\Seen)\r\n",
        boot.password
    );
    write_all(&mut io, &script).await;
    let text = read_until(&mut io, "A4 NO").await;
    assert!(text.contains("A1 OK"), "{text}");
    assert_ne!(boot.uid, 1);
    assert!(text.contains(&format!("UID {}", boot.uid)), "{text}");
    let a4 = tagged_line(&text, "A4 ");
    assert!(a4.contains("NO [READ-ONLY] read-only"), "{a4}");
    assert!(!text.contains(&boot.password), "{text}");
    assert!(!log_text().contains(&boot.password), "{}", log_text());
}

#[tokio::test]
async fn client_reads_one_message() {
    let boot = boot(
        local_directory("http://127.0.0.1:9/introspect"),
        30,
        86_400,
        false,
    )
    .await;
    let mut io = tls_connect(boot.bound.tls_addr(), Arc::clone(&boot.client)).await;
    let _greeting = read_until(&mut io, "\r\n").await;
    let script = format!(
        "A1 CAPABILITY\r\n\
         A2 LOGIN ada \"{}\"\r\n\
         A3 LIST \"\" \"*\"\r\n\
         A4 SELECT INBOX\r\n\
         A5 FETCH 1 (FLAGS UID RFC822.SIZE BODY.PEEK[HEADER.FIELDS (FROM DATE)])\r\n\
         A6 UID SEARCH ALL\r\n\
         A7 IDLE\r\n\
         DONE\r\n",
        boot.password
    );
    write_all(&mut io, &script).await;
    let text = read_until(&mut io, "A7 OK").await;
    let mut from = 0;
    for tag in [
        "A1 OK", "A2 OK", "A3 OK", "A4 OK", "A5 OK", "A6 OK", "A7 OK",
    ] {
        let at = text[from..].find(tag).unwrap_or(usize::MAX);
        assert!(at < usize::MAX, "{text}");
        from += at + tag.len();
    }
    let listed = text
        .lines()
        .any(|line| line.contains("LIST") && line.contains("INBOX"));
    assert!(listed, "{text}");
    assert_ne!(boot.uid, 1);
    let fetch = text
        .lines()
        .find(|line| line.contains("FETCH"))
        .unwrap_or("");
    assert!(fetch.contains(&format!("UID {}", boot.uid)), "{text}");
    assert!(!fetch.contains("\\Seen"), "{fetch}");
    assert!(text.contains("From: Ada <ada@example.com>"), "{text}");
    let search = tagged_line(&text, "* SEARCH");
    assert!(
        search
            .split_whitespace()
            .any(|word| word == boot.uid.to_string()),
        "{text}"
    );
    let idle_at = text.find("+ idling").unwrap_or(usize::MAX);
    let end_at = text.find("A7 OK").unwrap_or(0);
    assert!(idle_at < end_at, "{text}");
    assert!(!text.contains(&boot.password), "{text}");
}

#[tokio::test]
async fn bad_user_and_bad_password_match() {
    let boot = boot(
        local_directory("http://127.0.0.1:9/introspect"),
        30,
        86_400,
        false,
    )
    .await;
    let bad_user = login_line(&boot, "nobody", &boot.password).await;
    let bad_password = login_line(&boot, "ada", "not-the-password").await;
    assert_eq!(bad_user, bad_password);
    assert!(bad_user.contains("NO"), "{bad_user}");
    assert!(!bad_user.contains(&boot.password), "{bad_user}");
    assert!(!bad_user.contains("not-the-password"), "{bad_user}");
    assert!(!log_text().contains(&boot.password));
    assert!(!log_text().contains("not-the-password"));
}

#[tokio::test]
async fn plain_listener_rejects_login() {
    let boot = boot(
        local_directory("http://127.0.0.1:9/introspect"),
        30,
        86_400,
        true,
    )
    .await;
    let addr = boot.bound.plain_addr().expect("plain");
    let mut io = TcpStream::connect(addr).await.expect("plain connect");
    let greeting = read_until(&mut io, "\r\n").await;
    assert!(greeting.contains("LOGINDISABLED"), "{greeting}");
    assert!(!greeting.contains("AUTH="), "{greeting}");
    write_all(&mut io, "A1 LOGIN ada secret\r\n").await;
    let text = read_until(&mut io, "A1 ").await;
    assert!(text.contains("A1 NO"), "{text}");
    assert!(text.contains("login disabled"), "{text}");
}

#[tokio::test]
async fn idle_ends_at_the_pin() {
    let boot = boot(
        local_directory("http://127.0.0.1:9/introspect"),
        1,
        1,
        false,
    )
    .await;
    let mut io = tls_connect(boot.bound.tls_addr(), Arc::clone(&boot.client)).await;
    let _greeting = read_until(&mut io, "\r\n").await;
    let login = format!("A1 LOGIN ada \"{}\"\r\n", boot.password);
    write_all(&mut io, &login).await;
    let logged = read_until(&mut io, "A1 OK").await;
    assert!(logged.contains("A1 OK"), "{logged}");
    write_all(&mut io, "A2 SELECT INBOX\r\n").await;
    let selected = read_until(&mut io, "A2 OK").await;
    assert!(selected.contains("[READ-ONLY]"), "{selected}");
    write_all(&mut io, "A3 IDLE\r\n").await;
    let ended = read_for(&mut io, "* BYE", Duration::from_secs(5)).await;
    assert!(ended.contains("* BYE"), "{ended}");
}

#[tokio::test]
async fn metrics_path_lists_connections() {
    let boot = boot(
        local_directory("http://127.0.0.1:9/introspect"),
        30,
        86_400,
        false,
    )
    .await;
    let body = http_get(boot.bound.metrics_addr(), "/metrics").await;
    assert!(body.contains("peekbox_connections"), "{body}");
    let missing = http_get(boot.bound.metrics_addr(), "/other").await;
    assert!(missing.contains("404"), "{missing}");
}

#[tokio::test]
async fn metrics_lists_garage_and_manifests() {
    let boot = boot(
        local_directory("http://127.0.0.1:9/introspect"),
        30,
        86_400,
        false,
    )
    .await;
    let mut io = tls_connect(boot.bound.tls_addr(), Arc::clone(&boot.client)).await;
    let _greeting = read_until(&mut io, "\r\n").await;
    let login = format!("A1 LOGIN ada \"{}\"\r\n", boot.password);
    write_all(&mut io, &login).await;
    let logged = read_until(&mut io, "A1 OK").await;
    assert!(logged.contains("A1 OK"), "{logged}");
    write_all(&mut io, "A2 SELECT INBOX\r\n").await;
    let selected = read_until(&mut io, "A2 OK").await;
    assert!(selected.contains("A2 OK"), "{selected}");
    let body = http_get(boot.bound.metrics_addr(), "/metrics").await;
    assert!(
        body.contains("peekbox_garage_request_duration_seconds"),
        "{body}"
    );
    assert!(body.contains("peekbox_manifest_count"), "{body}");
    assert!(
        body.contains("peekbox_manifest_last_prune_timestamp_seconds"),
        "{body}"
    );
}

#[tokio::test]
async fn oauthbearer_uses_the_local_fake() {
    let _logs = log_sink();
    let token = format!("tok-{}", std::process::id());
    let secret = format!("sec-{}", std::process::id());
    let fake = Fake::spawn(200, r#"{"active":true,"sub":"ada"}"#);
    let file = secret_file(&secret);
    let directory = directory_at(
        &fake.url,
        &file,
        &phc(&format!("pw-{}", std::process::id())),
    );
    let boot = boot(directory, 30, 86_400, false).await;
    let mut io = tls_connect(boot.bound.tls_addr(), Arc::clone(&boot.client)).await;
    let _greeting = read_until(&mut io, "\r\n").await;
    write_all(&mut io, "A1 AUTHENTICATE OAUTHBEARER\r\n").await;
    let challenge = read_until(&mut io, "+").await;
    assert!(challenge.contains('+'), "{challenge}");
    let line = format!("{}\r\n", Base64::encode_string(&oauth_message(&token)));
    write_all(&mut io, &line).await;
    let text = read_until(&mut io, "A1 ").await;
    assert!(text.contains("A1 OK"), "{text}");
    assert!(!text.contains(&token), "{text}");
    assert!(!log_text().contains(&token), "{}", log_text());
    assert!(!log_text().contains(&secret), "{}", log_text());
    let request = fake.request();
    let request_text = String::from_utf8_lossy(&request);
    assert!(
        request_text.starts_with("POST /introspect"),
        "{request_text}"
    );
    assert!(request_text.contains("127.0.0.1"), "{request_text}");
}

#[tokio::test]
async fn plain_sasl_accepts_the_password() {
    let boot = boot(
        local_directory("http://127.0.0.1:9/introspect"),
        30,
        86_400,
        false,
    )
    .await;
    let mut io = tls_connect(boot.bound.tls_addr(), Arc::clone(&boot.client)).await;
    let _greeting = read_until(&mut io, "\r\n").await;
    write_all(&mut io, "A1 AUTHENTICATE PLAIN\r\n").await;
    let _challenge = read_until(&mut io, "+").await;
    let mut raw = vec![0];
    raw.extend(b"ada");
    raw.push(0);
    raw.extend(boot.password.as_bytes());
    write_all(&mut io, &format!("{}\r\n", Base64::encode_string(&raw))).await;
    let text = read_until(&mut io, "A1 ").await;
    assert!(text.contains("A1 OK"), "{text}");
    assert!(!text.contains(&boot.password), "{text}");
    assert!(!log_text().contains(&boot.password));
}

#[tokio::test]
async fn hostile_bytes_do_not_panic() {
    let boot = boot(
        local_directory("http://127.0.0.1:9/introspect"),
        30,
        86_400,
        false,
    )
    .await;
    let mut io = tls_connect(boot.bound.tls_addr(), Arc::clone(&boot.client)).await;
    let _greeting = read_until(&mut io, "\r\n").await;
    write_all(&mut io, "\0\0\r\n").await;
    let _ = read_for(&mut io, "BAD", Duration::from_secs(2)).await;
    let mut huge = vec![b'A'; 1_100_000];
    huge.extend(b"\r\n");
    let _ = io.write_all(&huge).await;
    let _ = io.flush().await;
    let _ = read_for(&mut io, "BAD", Duration::from_secs(3)).await;
    drop(io);
    let body = http_get(boot.bound.metrics_addr(), "/metrics").await;
    assert!(body.contains("peekbox_connections"), "{body}");
    let mut junk = TcpStream::connect(boot.bound.metrics_addr())
        .await
        .expect("metrics");
    junk.write_all(b"\0\0\0").await.expect("junk");
    drop(junk);
    let again = http_get(boot.bound.metrics_addr(), "/metrics").await;
    assert!(again.contains("peekbox_connections"), "{again}");
}

async fn boot(directory: Directory, poll: u64, pin: u64, plain: bool) -> Boot {
    let store = seed_store();
    let uid = read_mailbox(&store, "ada", "inbox", None)
        .expect("view")
        .entries
        .iter()
        .find(|entry| entry.jmap_id == "A")
        .expect("A")
        .uid;
    let (server, client) = cert_pair();
    let listen = "127.0.0.1:0".parse().expect("listen");
    let metrics = "127.0.0.1:0".parse().expect("metrics");
    let plain = plain.then(|| "127.0.0.1:0".parse().expect("plain"));
    let password = password_of();
    let settings =
        Settings::try_new(listen, metrics, plain, poll, pin, directory).expect("settings");
    let bound = serve(settings, server, store).await.expect("serve");
    Boot {
        bound,
        client,
        password,
        uid,
    }
}

fn tagged_line<'a>(text: &'a str, tag: &str) -> &'a str {
    text.lines()
        .find(|line| line.starts_with(tag))
        .unwrap_or("")
}

fn password_of() -> String {
    format!("pw-{}", std::process::id())
}

fn local_directory(url: &str) -> Directory {
    directory_at(url, "/tmp/peekbox-missing-secret", &phc(&password_of()))
}

fn directory_at(url: &str, secret_file: &str, hash: &str) -> Directory {
    let text = format!(
        "introspection_url = \"{url}\"\n\
         client_id = \"peekbox\"\n\
         client_secret_file = \"{secret_file}\"\n\
         \n\
         [[users]]\n\
         name = \"ada\"\n\
         password_hash = \"{hash}\"\n\
         accounts = [\"ada\"]\n"
    );
    Directory::from_toml(&text).expect("directory")
}

fn phc(password: &str) -> String {
    let params = Params::new(8, 1, 1, None).expect("argon2 params");
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    argon
        .hash_password_with_salt(password.as_bytes(), b"testsalt")
        .expect("hash")
        .to_string()
}

fn seed_store() -> MemoryStore {
    let store = MemoryStore::new("");
    store
        .set_policy(Policy {
            compact_every_commits: 100,
            compact_every_secs: u64::MAX / 4,
            prune_interval_secs: u64::MAX / 4,
            retention_secs: 100,
            max_pin_secs: 10,
        })
        .expect("policy");
    let state = JmapState::new("m0", "m1", "c1", "a1").expect("state");
    let _ = store
        .commit_mailbox_list(
            "ada",
            &[MailboxRow {
                id: "inbox".to_string(),
                name: "Inbox".to_string(),
                role: Some(MailboxRole::Inbox),
                parent: None,
            }],
            &state,
        )
        .expect("list");
    let _ = store
        .commit_mailbox(
            "ada",
            "inbox",
            &[MailIn {
                jmap_id: "A".to_string(),
                flags: Vec::new(),
                internaldate: DATE.to_string(),
                body: RAW.to_vec(),
            }],
            &JmapState::new("s1", "m1", "c1", "a1").expect("state"),
        )
        .expect("mail");
    store
}

fn cert_pair() -> (std::sync::Arc<rustls::ServerConfig>, Arc<ClientConfig>) {
    let CertifiedKey { cert, signing_key } =
        generate_simple_self_signed(vec!["localhost".to_string()]).expect("cert");
    let cert_der = CertificateDer::from(cert.der().to_vec());
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(signing_key.serialize_der()));
    let server = server_config(vec![cert_der.clone()], key).expect("server config");
    let mut roots = RootCertStore::empty();
    roots.add(cert_der).expect("root");
    let client = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    (server, Arc::new(client))
}

async fn tls_connect(addr: SocketAddr, client: Arc<ClientConfig>) -> TlsStream<TcpStream> {
    let tcp = TcpStream::connect(addr).await.expect("tcp");
    let name = ServerName::try_from("localhost").expect("name");
    TlsConnector::from(client)
        .connect(name, tcp)
        .await
        .expect("tls")
}

async fn login_line(boot: &Boot, user: &str, password: &str) -> String {
    let mut io = tls_connect(boot.bound.tls_addr(), Arc::clone(&boot.client)).await;
    let _greeting = read_until(&mut io, "\r\n").await;
    write_all(&mut io, &format!("A1 LOGIN {user} \"{password}\"\r\n")).await;
    read_until(&mut io, "A1 ").await
}

async fn write_all(io: &mut (impl AsyncWrite + Unpin), text: &str) {
    io.write_all(text.as_bytes()).await.expect("write");
    io.flush().await.expect("flush");
}

async fn read_until(io: &mut (impl AsyncRead + Unpin), needle: &str) -> String {
    read_for(io, needle, Duration::from_secs(5)).await
}

async fn read_for(io: &mut (impl AsyncRead + Unpin), needle: &str, wait: Duration) -> String {
    let mut got = Vec::new();
    let mut buf = [0_u8; 2048];
    let deadline = Instant::now() + wait;
    while !String::from_utf8_lossy(&got).contains(needle) {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        let read = tokio::time::timeout(left, io.read(&mut buf)).await;
        match read {
            Err(_) | Ok(Ok(0) | Err(_)) => break,
            Ok(Ok(size)) => got.extend_from_slice(&buf[..size]),
        }
    }
    String::from_utf8_lossy(&got).into_owned()
}

async fn http_get(addr: SocketAddr, path: &str) -> String {
    let mut io = TcpStream::connect(addr).await.expect("http");
    let request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    write_all(&mut io, &request).await;
    let mut body = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(2), io.read_to_end(&mut body)).await;
    String::from_utf8_lossy(&body).into_owned()
}

fn oauth_message(token: &str) -> Vec<u8> {
    let mut message = b"n,a=ada,\x01auth=Bearer ".to_vec();
    message.extend(token.as_bytes());
    message.extend(b"\x01\x01");
    message
}

fn secret_file(secret: &str) -> String {
    let path = std::env::temp_dir().join(format!("peekbox-server-secret-{}", std::process::id()));
    let mut bytes = secret.as_bytes().to_vec();
    bytes.push(b'\n');
    std::fs::write(&path, bytes).expect("secret");
    path.display().to_string()
}

fn log_sink() -> Arc<Mutex<Vec<u8>>> {
    static SINK: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();
    Arc::clone(SINK.get_or_init(|| {
        let sink = Arc::new(Mutex::new(Vec::new()));
        let writer = Arc::clone(&sink);
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(tracing::Level::TRACE)
            .with_writer(move || LogIo(Arc::clone(&writer)))
            .finish();
        let _ = tracing::subscriber::set_global_default(subscriber);
        sink
    }))
}

fn log_text() -> String {
    let bytes = log_sink().lock().expect("log").clone();
    String::from_utf8_lossy(&bytes).into_owned()
}

struct LogIo(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for LogIo {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("log").extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Fake {
    url: String,
    request: Arc<Mutex<Vec<u8>>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl Fake {
    fn spawn(status: u16, body: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let address = listener.local_addr().expect("addr");
        listener.set_nonblocking(true).expect("nonblocking");
        let request = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&request);
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let join = thread::spawn(move || loop {
            if stop_flag.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            match listener.accept() {
                Ok((mut socket, _)) => {
                    let _ = socket.set_read_timeout(Some(Duration::from_secs(2)));
                    let got = read_http(&mut socket);
                    if let Ok(mut guard) = captured.lock() {
                        guard.clone_from(&got);
                    }
                    if complete(&got) {
                        let header = format!(
                            "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = socket.write_all(header.as_bytes());
                        let _ = socket.write_all(body.as_bytes());
                        let _ = socket.flush();
                    }
                    break;
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(20));
                }
                Err(_) => break,
            }
        });
        Self {
            url: format!("http://{address}/introspect"),
            request,
            stop,
            join: Some(join),
        }
    }

    fn request(&self) -> Vec<u8> {
        self.request.lock().expect("request").clone()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn read_http(socket: &mut std::net::TcpStream) -> Vec<u8> {
    let mut got = Vec::new();
    let mut buf = [0_u8; 2048];
    loop {
        match socket.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(size) => {
                got.extend_from_slice(&buf[..size]);
                if complete(&got) || got.len() > 65_536 {
                    break;
                }
            }
        }
    }
    got
}

fn complete(buf: &[u8]) -> bool {
    let Some(split) = buf.windows(4).position(|window| window == b"\r\n\r\n") else {
        return false;
    };
    let head = &buf[..split];
    let body = &buf[split + 4..];
    let Some(length) = content_length(head) else {
        return false;
    };
    body.len() >= length
}

fn content_length(head: &[u8]) -> Option<usize> {
    for line in head.split(|byte| *byte == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let Some(colon) = line.iter().position(|byte| *byte == b':') else {
            continue;
        };
        let (name, rest) = line.split_at(colon);
        if !name.eq_ignore_ascii_case(b"content-length") {
            continue;
        }
        let value = rest[1..].trim_ascii();
        return std::str::from_utf8(value).ok()?.parse().ok();
    }
    None
}
