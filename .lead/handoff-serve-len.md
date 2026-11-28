# serve-len handoff

Branch: serve-len
Base: 037b2ff60ffd308d3673229b02245695451595b2
Code tip: 1fdb4293ed97612dabfa48c27ec003370b5f9136
This note is the next commit. It does not change the code.

`literal_skip` returns the body length to skip.
The function is next to `literal_reject`.
It reads one literal header.
A sync header and a non-sync header use that length.
A length above 4294967295 is not a literal.

`serve.rs` asks `literal_skip` for that length.
`serve.rs` does not contain `CRLF_DUE`.
`serve.rs` does not insert `+` into a header.
`serve.rs` does not mask a discard bit.

`note_store` counts a server reply that ends with ` NO store`.
It does not count that text inside a message literal.
A reply after a literal body counts.
IMAP command results stay the same.

Tests in `crates/peekbox-imap/src/session/bytes.rs`:

- a_sync_header_skips_its_body
- a_non_sync_header_skips_its_body
- a_length_past_u32_is_not_a_skip

Tests in `crates/peekbox/src/serve.rs`:

- note_store_ignores_a_body_line
- note_store_counts_a_server_reply
- note_store_counts_a_reply_after_a_body
- a_length_past_u32_does_not_hide_a_store_reply

Before `literal_skip` existed, `rustcheck .` in `crates/peekbox-imap` failed.
The error was `no literal_skip in session::bytes`.

Before the edit, `rustcheck .` in `crates/peekbox` passed.
After the edit, those store reply tests still passed.

Commands use rustc 1.98.1.
`CARGO_TARGET_DIR` is `/Users/stef/.cache/cargo-target`.

- `rustcheck --clippy .` in `crates/peekbox-imap` passed.
- `rustcheck --clippy .` in `crates/peekbox` passed.
- `cargo clippy --offline --all-targets -- -D warnings -W clippy::pedantic` passed in both crates.

```
crates/peekbox/src/serve.rs
L0 note_store
L1   store_reply
L2     accepted_body_end
L3       literal_skip core
L2     line_is_store
```

| file | isolate | perf | read | note |
| --- | --- | --- | --- | --- |
| crates/peekbox/src/serve.rs | gold | ok | gold | `note_store` asks `literal_skip`. It does not copy the discard bits. |
| crates/peekbox-imap/src/session/bytes.rs | gold | ok | ok | `literal_skip` uses `read_header`. `literal_reject` uses that header parser. |

The old leak is closed.
`CRLF_DUE` stays private in `bytes.rs`.
