GO d6f5f44a3db34b6d8dc29b165bb346f67e897ea5 55

Spine: read config, bind, check auth, push one snapshot command, write the reply.

Hot: `open_literal` in `session/bytes.rs`. Do not split that scan. `fields` and `contains_ci` stay dense. `match_bytes` stays inside the 256-byte list cap.

| file | isolate | perf | read | note |
| --- | --- | --- | --- | --- |
| Dockerfile | gold | gold | gold | Pinned image. Static binary. No secret in the image. |
| README.md | gold | gold | gold | Usage stays short on purpose. |
| deny.toml | gold | gold | gold | The license list is the allow list. |
| crates/peekbox/Cargo.toml | gold | gold | gold | One package. Versions are pinned. |
| crates/peekbox/Cargo.lock | ok | ok | ok | Cargo lock pin. Not a product spine. No paid path. Generated text. |
| crates/peekbox/src/main.rs | gold | gold | gold | Read config, open the store, serve, then wait. |
| crates/peekbox/src/lib.rs | gold | gold | gold | The public list is the server sentence. |
| crates/peekbox/src/config.rs | gold | ok | gold | `settings` clones the directory for each task. `into_s3` clones the non-secret fields once. Drop still zeros the keys. |
| crates/peekbox/src/error.rs | gold | gold | gold | One static error. No secret in the text. |
| crates/peekbox/src/gate.rs | gold | ok | gold | `needs_auth` owns the pre-auth list. Password bytes are owned so Drop can zero them. |
| crates/peekbox/src/http.rs | gold | gold | gold | One `GET /metrics`. The head stops at 8 KiB. |
| crates/peekbox/src/serve.rs | gold | ok | gold | Each chunk is owned for the store thread. `literal_skip` owns the body length. |
| crates/peekbox/src/store.rs | gold | gold | gold | One shared handle. A list records count, age, and prune. |
| crates/peekbox/src/tls.rs | gold | gold | gold | Load the chain, then build one server config. |
| crates/peekbox/src/wire.rs | gold | ok | gold | Pre-auth lines. Status needs an owned tag. The fallback line is static. |
| crates/peekbox/benches/mailbox.rs | ok | gold | gold | `bench_policy` matches the imap test policy. This package cannot call `cfg(test)`. |
| crates/peekbox/tests/readme.rs | gold | gold | gold | The README example must parse. |
| crates/peekbox/tests/server.rs | ok | ok | gold | Black-box socket tests. Local `phc` stays here because auth `test_support` is private. No paid path. |
| crates/peekbox-imap/Cargo.toml | gold | gold | gold | One package. Versions are pinned. |
| crates/peekbox-imap/Cargo.lock | ok | ok | ok | Cargo lock pin. Not a product spine. No paid path. Generated text. |
| crates/peekbox-imap/src/lib.rs | gold | gold | gold | The public list is the session sentence. |
| crates/peekbox-imap/src/body.rs | ok | ok | ok | `nstring` turns a codec reject into NIL after FETCH rejects NUL. `fields` owns each header line. `contains_ci` walks one message. Envelope is the spine. |
| crates/peekbox-imap/src/fetch.rs | gold | gold | gold | One match names each FETCH item. |
| crates/peekbox-imap/src/mail.rs | gold | ok | gold | Every row owns flags and date. One `Mail` serves FETCH and SEARCH. The set gates blob bytes only. |
| crates/peekbox-imap/src/names.rs | gold | gold | gold | INBOX is one mailbox. A long wildcard is rejected. |
| crates/peekbox-imap/src/reject.rs | gold | gold | gold | One write list. |
| crates/peekbox-imap/src/search.rs | gold | gold | gold | One match names each search key. Do not split it. |
| crates/peekbox-imap/src/section.rs | gold | gold | gold | One partial slice. |
| crates/peekbox-imap/src/seqset.rs | gold | gold | gold | Parse, then resolve. |
| crates/peekbox-imap/src/session.rs | gold | gold | gold | `caps` takes `plain` and `before_login`. It does not read a session. |
| crates/peekbox-imap/src/session/bytes.rs | gold | gold | gold | `open_literal` stays one index loop. |
| crates/peekbox-imap/src/session/command.rs | gold | ok | gold | `needs_auth` owns the pre-auth list. SELECT owns the pin. STATUS recounts unseen and deleted for each asked item. |
| crates/peekbox-imap/src/session/command/tests/test_policy.rs | gold | gold | gold | One test policy. |
| crates/peekbox-imap/src/wire.rs | gold | ok | gold | Session lines. Status needs an owned tag. The fallback line is static. |
| crates/peekbox-imap/tests/common/mod.rs | gold | gold | gold | One mailbox stub for the black-box tests. |
| crates/peekbox-imap/tests/idle_line.rs | gold | gold | gold | One IDLE script. |
| crates/peekbox-imap/tests/idle_literal.rs | gold | gold | gold | IDLE literals stay in the byte machine. |
| crates/peekbox-imap/tests/idle_pin.rs | gold | gold | gold | The pin end is one script. |
| crates/peekbox-imap/tests/plain.rs | gold | gold | gold | One plain socket. |
| crates/peekbox-imap/tests/read.rs | ok | ok | gold | `line` is generic over `ReadStore`. `common::cmd` is `MemoryStore` only. No paid path. |
| crates/peekbox-auth/Cargo.toml | gold | gold | gold | One package. Versions are pinned. |
| crates/peekbox-auth/Cargo.lock | ok | ok | ok | Cargo lock pin. Not a product spine. No paid path. Generated text. |
| crates/peekbox-auth/src/lib.rs | gold | gold | gold | Load a directory, then check a password or a token. |
| crates/peekbox-auth/src/bearer.rs | gold | gold | gold | Both bearer forms call `accept`. |
| crates/peekbox-auth/src/config.rs | gold | gold | gold | `validate` is the gate. `url_ok` is the URL check. |
| crates/peekbox-auth/src/error.rs | gold | gold | gold | One denial for a bad user and a bad password. |
| crates/peekbox-auth/src/introspect.rs | gold | gold | gold | Read the secret, POST the token, read `sub`. No redirect. |
| crates/peekbox-auth/src/login.rs | gold | gold | gold | Username check, then password check. |
| crates/peekbox-auth/src/password.rs | gold | gold | gold | Argon2 stays inside the memory cap. A missing user still pays that cost. |
| crates/peekbox-auth/src/plain.rs | gold | gold | gold | Parse the three fields, then `login`. |
| crates/peekbox-auth/src/secret.rs | gold | gold | gold | Debug hides the value. Drop zeros it. |
| crates/peekbox-auth/src/test_support.rs | gold | gold | gold | One argon2 fixture. No password in the repo. |
| crates/peekbox-metrics/Cargo.toml | gold | gold | gold | One package. The client is pinned. |
| crates/peekbox-metrics/Cargo.lock | ok | ok | ok | Cargo lock pin. Not a product spine. No paid path. Generated text. |
| crates/peekbox-metrics/src/lib.rs | gold | ok | gold | Each label key owns its strings. The registry clone is the collector handle. |

crates/peekbox/src/main.rs
L0 run
L1   Config::from_toml core
L1   load_files core
L1   S3Store::open core
L1   serve core

crates/peekbox/src/serve.rs
L0 run_tls
L1   authorize
L2     Gate::push core
L1   push_session
L2     Session::push core
L1   session_loop
L2     push_session
L3       Session::push core

crates/peekbox/src/gate.rs
L0 dispatch
L1   is_write core
L1   needs_auth core
L1   login
L2     Directory::login core

crates/peekbox-imap/src/session.rs
L0 push
L1   step
L2     decode_command
L3       dispatch core

crates/peekbox-imap/src/session/command.rs
L0 dispatch
L1   is_write core
L1   needs_auth core
L1   run
L2     fetch
L3       load_mails_in_set core
L3       fetch_lines core

crates/peekbox-imap/src/session/bytes.rs
L0 step
L1   literal_reject core

crates/peekbox-auth/src/password.rs
L0 login
L1   password_matches core

Leaks: none.
