mod common;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::thread;
use std::time::Duration;

use peekbox_imap::serve_plain;

use common::open_store;

#[test]
fn a_plain_socket_disables_login() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let server = thread::spawn(move || {
        serve_plain(&listener, open_store(), Vec::new()).expect("serve");
    });
    let mut sock = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    sock.set_read_timeout(Some(Duration::from_secs(2)))
        .expect("timeout");
    let greet = read_some(&mut sock);
    assert!(greet.contains("LOGINDISABLED"), "{greet}");
    assert!(!greet.contains("AUTH="), "{greet}");
    sock.write_all(b"A1 LOGIN user secret\r\n").expect("write");
    sock.flush().expect("flush");
    let reply = read_some(&mut sock);
    assert!(reply.contains("A1 NO"), "{reply}");
    drop(sock);
    server.join().expect("join");
}

fn read_some(sock: &mut TcpStream) -> String {
    let mut buf = [0; 4096];
    let n = sock.read(&mut buf).expect("read");
    String::from_utf8_lossy(&buf[..n]).into_owned()
}
