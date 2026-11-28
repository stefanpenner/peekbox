# serve-literal handoff

Branch: serve-literal
Base: c07d9852eadeec97e9bee71a845fc93d4b3b3feb
Code tip: 18d12c3628ac4e5de563ebf2d96ed1ff6ab0933b
This note is the next commit. It does not change the code.

`serve.rs` does not parse a `{n}` length.
`literal_reject` is the one literal rule.
`note_store` counts a server reply that ends with ` NO store`.
It does not count that text inside a message literal.
The rule must accept the literal length.
A length above 4294967295 is not a literal.
A store reply after that length counts.

The store read uses one std thread.
The store call blocks.
One accept error does not stop a listener.

Tests in `crates/peekbox/src/serve.rs`:

- a_length_past_u32_does_not_hide_a_store_reply
- note_store_ignores_a_body_line
- note_store_counts_a_server_reply
- note_store_counts_a_reply_after_a_body
- a_large_literal_does_not_rename_the_next_command
- one_accept_error_does_not_stop_the_listener
- stop_ends_the_accept_loop
- store_work_can_block_on

Before the fix, `{4294967296}` hid the next `A1 NO store` line.
`rustcheck .` in `crates/peekbox` failed that test.
The run reported 26 passed and 1 failed.

After the fix, that reply counts one store error.
The same test passed.

Commands use rustc 1.98.1.
`CARGO_TARGET_DIR` is `/Users/stef/.cache/cargo-target`.

- `rustcheck --clippy .` in `crates/peekbox` passed.
- `rustcheck --clippy .` in `crates/peekbox-imap` passed.
- `cargo clippy --all-targets -- -D warnings -W clippy::pedantic` passed in both crates.

`body_len` reads the low 32 bits of the discard count.
Bit 32 means the command CRLF is still due.
`bytes.rs` uses the same bits.
This change does not edit `bytes.rs`.

```
crates/peekbox/src/serve.rs
L0 note_store
L1   store_reply
L2     accepted_body_end
L3       accepted_len
L4         literal_reject core
L2     line_is_store
```

| file | isolate | perf | read | note |
| --- | --- | --- | --- | --- |
| crates/peekbox/src/serve.rs | leak | ok | ok | `literal_reject` sets the length. `CRLF_DUE` repeats the discard bits from `bytes.rs`. |

Leak in `serve.rs`, isolate: `CRLF_DUE` repeats the discard bit rule in `bytes.rs`.
