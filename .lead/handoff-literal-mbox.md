# literal mailbox handoff

Branch: literal-mbox-e2e
Base: 704691ae9e4c352a991e2eb1d57b5fc4f039fd04
Code tip: a917a3ec1770ba118f4fc346f354335d3232e19d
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
The next command after that first header still runs.
`{05+}` still skips 5 bytes. `{15+}` still skips 15 bytes.
A write command with a literal still returns NO `[READ-ONLY]`.
The server does not send `+` for a rejected literal.
A literal that is not a mailbox name still returns BAD `literal`.
`literal_reject` remains the rule for a rejected literal that is first.
`serve.rs` does not parse `{n}`.

A rejected sync literal after an accepted one returns BAD `literal`.
The server sends no `+`.
`discard` stays 0.
The bytes after that header are the next command.
A non-sync literal after an accepted one still skips its body.
A failed mailbox command does not run the literal body as a command.
`fail_line` does not split that body.
When that failed command and the next command share one buffer, the server returns BAD `literal`.
A rejected synchronizing literal has no body.
The next command starts at the first byte after that header CRLF.
The server does not skip that length.
`discard` stays 0.
The server sends no `+` for that rejected header.
This holds for lengths 0, 4, 9, 14, 100, 1024, and 1025.
A non-synchronizing literal still consumes its body.
Every complete mailbox argument advances the slot.
That includes an atom such as `*`.
A literal after those arguments is rejected.
It has no body.

## Tests

Before the accept fix, `A1 SELECT {5}` returned `A1 BAD literal`.
After that fix, that header returns `+ continue`.
The next bytes `&AOk-` open that mailbox.

Before the reject-sync fix, `A2 NOOP` after `X {1025}` returned an empty reply.
`discard` had eaten that command.
Before the body fix, `A1 SELECT {14}` with body `A2 NOOP` and `XXXX {3}` returned `A2 OK noop`.
Before the same-buffer fix, `A1 SELECT {5}` then `INBOX {100}` and `A2 NOOP` in one push returned `A1 BAD literal` only.
`A2` did not run.
Before this fix, the same push with `{0}` or `{4}` returned `A1 BAD command unknown` only.
`{9}` returned `A1 BAD literal` only.
`{14}`, `{100}`, `{1024}`, and `{1025}` already ran `A2`, because those bodies did not fit.
Before this fix, `A1 LIST {3}` then `ABC * {0}` and `A2 NOOP` returned `A1 BAD command unknown` only.
The same LIST form with `{8}` and `A2 STATUS` returned `A1 BAD command unknown` only.
`*` did not advance the slot.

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
- `session::command::tests::a_rejected_sync_literal_after_an_accepted_one_keeps_the_next_command`
- `session::command::tests::a_failed_mailbox_command_does_not_run_the_literal_body`
- `session::command::tests::a_failed_mailbox_command_keeps_the_same_buffer_tail`
- `session::command::tests::a_rejected_sync_literal_keeps_the_next_command_at_every_length`
- `session::command::tests::a_list_atom_keeps_the_next_command`
- `session::command::tests::a_list_atom_keeps_a_following_status`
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
L3       fail_mailbox
L4         command_tail core
L2     reject_sync
L2     reject_mailbox
```

| file | isolate | perf | read | note |
| --- | --- | --- | --- | --- |
| crates/peekbox-imap/src/session/bytes.rs | ok | ok | ok | One scan accepts the mailbox literal. Every complete argument advances the slot. A rejected sync literal has no body. |
| crates/peekbox-imap/src/session.rs | gold | ok | gold | `mailbox_plus` stores the header that already got `+`. |
| crates/peekbox-imap/src/session/command.rs | — | — | — | Tests only. |

Leak: `OpenCmd` and `HeaderAt` in `bytes.rs` are scan records, not product nouns.
