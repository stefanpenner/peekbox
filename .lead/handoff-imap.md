# peekbox-imap handoff

Repair commit: c18428febbb4b26e2a44da348ef324dbb8fd3c0d
Crate commit: 624a8053f71123f025ebf2e2fc482614d4dd064c
Branch: imap
Base: 8a66007
The branch tip is the child of the repair commit. That child only updates this file.

Test command: cargo test --manifest-path crates/peekbox-imap/Cargo.toml --offline --all-targets
Pass count: 22

Clippy command: cargo clippy --manifest-path crates/peekbox-imap/Cargo.toml --offline --all-targets -- -D warnings -W clippy::pedantic
Clippy result: clean
fmt command: cargo fmt --all -- --check in crates/peekbox-imap
fmt result: clean

Code-taste: the session spine is gold. No fail mark.

| file | isolate | perf | read | note |
| session.rs | gold | gold | gold | push, step, dispatch, run. STATUS copies the pin |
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

A sync literal reject keeps the next command. An empty LIST returns the delimiter and the root. The session pins the mailbox. IDLE ends when the pin age reaches max_pin_secs. A store error during IDLE returns a tagged NO.
