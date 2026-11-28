# peekbox server handoff

Branch: server
Base: aacfd41
Series tip: d7decdbbad9f03771501849f17d248fefdbe1e05
This file is the branch tip commit. Its parent is the series tip.

Test command: cargo test --manifest-path crates/peekbox/Cargo.toml --all-targets
Pass count: 12

Clippy command: cargo clippy --manifest-path crates/peekbox/Cargo.toml --all-targets -- -D warnings -W clippy::pedantic
Clippy result: clean

fmt command: cargo fmt --all -- --check
fmt result: clean

Code-taste grade: gold
Fail marks: none

| file | isolate | perf | read | note |
| serve.rs | gold | gold | gold | one bare thread per store call |
| gate.rs | gold | gold | gold | push until the gate needs more bytes |
| wire.rs | gold | gold | — | one encode path |
| http.rs | gold | gold | — | GET /metrics |
| config.rs | gold | gold | gold | auth text stays in Directory |
| main.rs | gold | gold | gold | read config, then serve |

Spine: accept a socket, check auth, then run one read-only session.

```
crates/peekbox/src/serve.rs
L0 serve
L1   accept_tls
L2     run_tls
L3       authorize
L4         Gate::push core
L3       session_loop
L4         push_session
L5           Session::push core
```

```
crates/peekbox/src/gate.rs
L0 push
L1   step
L2     step_command
L3       dispatch core
```

The binary uses ReadStore only. It does not commit or delete.
The wire uid is the synth uid. A write returns NO [READ-ONLY] read-only.
Default TLS is [::]:993. Metrics listen on 127.0.0.1:9090 at /metrics.
IDLE ends at max_pin_secs. The default is 86400.
S3Store calls block_on, so each store call runs on one bare thread.
Logs do not contain passwords or tokens.
No real key, password, or token is in the commit.
