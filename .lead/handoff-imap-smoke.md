# IMAP smoke handoff

Branch: imap-smoke
Base: 68ee465cd35e32f38e1f13226dcd28e6881c8077
Series tip: cf23fb9548bb245375ff0252a427096de7f44122
This file is the branch tip commit. Its parent is the series tip.

Test command: cargo test --manifest-path crates/peekbox/Cargo.toml client_reads_one_message -- --nocapture
Result: ok. 1 passed. 0 failed. 0 ignored. 0 measured. 9 filtered out.

rustcheck command: rustcheck crates/peekbox --clippy
Result: PASS fmt ok · clippy ok · test ok

Clippy command: cargo clippy --manifest-path crates/peekbox/Cargo.toml --all-targets -- -D warnings -W clippy::pedantic
Clippy result: clean

Code-taste grade: gold
Fail marks: none

| file | isolate | perf | read | note |
| crates/peekbox/tests/server.rs | gold | — | gold | one read script |

Spine: the client reads one message, then ends IDLE.

```
crates/peekbox/tests/server.rs
L0 client_reads_one_message
L1   boot
L1   tls_connect
L1   write_all
L1   read_until core
```

The test sends CAPABILITY, LOGIN, LIST, SELECT, FETCH, UID SEARCH, and IDLE.
DONE ends IDLE.
The test does not send a write.
The FETCH line contains the uid and does not contain \Seen.
The reply contains From: Ada <ada@example.com>.
LIST names INBOX.
UID SEARCH contains that uid.
The server code is unchanged.
