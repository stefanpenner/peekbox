# peekbox-imap handoff

Crate commit: 740ecbcbcb43e83ad22d0cb1224c02f3179c5a3d
Branch: imap
Base: dbdfd78
The branch tip is the child of the crate commit. That child only adds this file.

Test command: cargo test --manifest-path crates/peekbox-imap/Cargo.toml --offline
Pass count: 18

Clippy command: cargo clippy --manifest-path crates/peekbox-imap/Cargo.toml --offline --all-targets -- -D warnings -W clippy::pedantic
Clippy result: clean
fmt command: cargo fmt --all -- --check in crates/peekbox-imap
fmt result: clean

Code-taste: the session spine is gold. No fail mark.

| file | isolate | perf | read | note |
| session.rs | gold | gold | gold | push, step, dispatch, run |
| wire.rs | gold | gold | gold | one encode path |
| reject.rs | gold | gold | — | write policy |
| seqset.rs | gold | gold | — | parse and resolve |
| section.rs | gold | gold | — | slice |
| names.rs | gold | ok | — | one row per pattern byte |
| body.rs | gold | ok | — | header copy |
| fetch.rs | gold | ok | gold | one copy into the reply |
| search.rs | gold | ok | gold | resolves a set for each message |
| mail.rs | gold | ok | gold | one blob read |

```
src/session.rs
L0 push
L1   step
L2     dispatch
L3       run core
```

The crate uses ReadStore only. It does not commit or delete. The wire uid is synth_uid. The vector tests load seqset.json, slice.json, and reject.json. A verifier agent was not started. Those tests passed.

A plain socket sends LOGINDISABLED and rejects LOGIN. BODY does not set \Seen. A write returns NO [READ-ONLY] read-only.
