# literal mailbox handoff

Branch: literal-mbox-e2e
Base: 704691ae9e4c352a991e2eb1d57b5fc4f039fd04
Code tip: 12f6878cb082cb6d3a4f40699f741fb468c621c1
This note is the next commit. It does not change the code.

Do not land this branch.
Do not push this branch.

## Behavior

The server accepts a synchronizing literal on SELECT, EXAMINE, LIST, LSUB, and STATUS.
The literal is the mailbox name.
The server sends one `+ continue` line, then reads the literal bytes.
One `+` is sent for each accepted literal whose body is not in the buffer yet.
The existing modified UTF-7 decoder reads those bytes.
`&AOk-` opens the mailbox whose leaf is `é`.
A bad encoding returns NO `bad encoding`.
ASCII `Sent` stays `Sent`.
SELECT INBOX still opens the role inbox.
A mailbox literal longer than 1024 bytes is not read.
`{05+}` still skips 5 bytes. `{15+}` still skips 15 bytes.
A write command with a literal still returns NO `[READ-ONLY]`.
The server does not send `+` for a rejected literal.
A literal that is not a mailbox name still returns BAD `literal`.
`literal_reject` remains the rule for a rejected literal.
`serve.rs` does not parse `{n}`.

## Tests

Before the fix, `A1 SELECT {5}` returned `A1 BAD literal`.
After the fix, that header returns `+ continue`.
The next bytes `&AOk-` open that mailbox.

- `session::command::tests::a_sync_literal_select_opens_eacute`
- `session::command::tests::a_sync_literal_name_is_accepted_on_each_read_command`
- `session::command::tests::a_padded_sync_literal_selects_sent`
- `session::command::tests::a_literal_inbox_opens_the_role_inbox`
- `session::command::tests::a_bad_literal_encoding_returns_no`
- `session::command::tests::a_short_literal_waits_without_a_second_plus`
- `session::command::tests::a_complete_sync_literal_does_not_ask_again`
- `session::command::tests::a_long_mailbox_literal_stays_a_rejected_sync_literal`
- `session::command::tests::a_write_literal_stays_read_only`
- `session::command::tests::a_literal_that_is_not_a_mailbox_name_stays_bad`
- `session::command::tests::a_nul_in_a_mailbox_literal_is_not_a_command`
- `session::bytes::tests::a_non_sync_header_skips_its_body`
- `read::padded_non_sync_literal_discards_the_body`

## Proof

The rustc is 1.98.1.
`RUSTC` is `/Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc`.
`CARGO_TARGET_DIR` is `/Users/stef/.cache/cargo-target`.

`rustcheck --clippy` passed in `crates/peekbox-imap`.
`rustcheck --clippy` passed in `crates/peekbox`.
Pedantic clippy still fails at `src/fetch.rs:74` (`section.to_vec()`).
This change does not edit `fetch.rs`.

## Taste

Grade: ok

```
crates/peekbox-imap/src/session/bytes.rs
L0 step_command
L1   mailbox_literal core
L1   step_mailbox
L2     wait_mailbox
L2     decode_mailbox
L3       finish_decode
L4         dispatch core
```

| file | isolate | perf | read | note |
| --- | --- | --- | --- | --- |
| crates/peekbox-imap/src/session/bytes.rs | ok | ok | ok | One scan accepts the mailbox literal. `literal_reject` is unchanged. |
| crates/peekbox-imap/src/session.rs | gold | ok | gold | `mailbox_plus` stores the header that already got `+`. |
| crates/peekbox-imap/src/session/command.rs | — | — | — | Tests only. |

Leak: `OpenCmd` and `HeaderAt` in `bytes.rs` are scan records, not product nouns.
