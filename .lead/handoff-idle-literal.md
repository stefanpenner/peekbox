# idle-literal handoff

Branch: idle-line
Base: eab80d8a911c8ab5b0d0db4088cfbb5974a9dca2
Code tip: 4d9e30d192c167074ca8caad05028fb245c95b10
This note is the next commit. It does not change the code.

A literal body does not run as a command.
During IDLE, `A2 NOOP {19+}` keeps the phase Idle and keeps the IDLE tag.
The FETCH bytes in that body do not return `Body text` and do not return `A3 OK fetch`.
The same holds for one buffer that starts with `A1 IDLE`, and for `DONE{19+}`.
A sync `{0}` after a non-sync body does not end the scan.
`A1 NOOP {19}` still runs the next command.
A later `{19+}` still hides the mail.
A line that is not DONE still gets one BAD. DONE still answers the IDLE tag with OK.

A partial header after a finished non-sync body stays in the buffer.
The first push `A1 SEARCH TEXT {1+}\r\nZ{0}` returns `A1 BAD`.
The next push `\r\nA3 FETCH 1 RFC822\r\n` does not return the mail.
The first push that ends in `{19` does the same for the next push `}\r\nA3 FETCH 1 RFC822\r\n`.
One push of `A1 SEARCH TEXT {1+}\r\nZ{0}\r\nA3 FETCH 1 RFC822\r\n` still returns `A1 BAD literal` only.
The line-too-long reply stays `* BAD line too long`.

Tests in crates/peekbox-imap/tests/idle_literal.rs:

- a_non_sync_body_during_idle_is_not_a_command
- one_idle_buffer_does_not_run_the_literal_body
- a_done_literal_does_not_run_the_body
- a_sync_zero_in_a_non_sync_tail_is_not_a_command
- a_sync_zero_after_a_split_body_is_not_a_command
- a_later_non_sync_header_still_hides_the_mail
- a_leading_sync_header_still_runs_the_next_command
- a_partial_header_stays_until_the_next_push
- a_partial_length_stays_until_the_next_push

Before the fix, the IDLE probes answered `A3 BAD command unknown`.
The `{0}` probes returned `Body text` and `A3 OK fetch`.
After the fix, those probes do not return the mail.
Before this repair, the two-push probes also returned `Body text` and `A3 OK fetch`.
After this repair, those two pushes do not return the mail.

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
RUSTC is /Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc.
The directory is crates/peekbox-imap.

- rustcheck . --clippy passed. fmt, clippy, and the crate tests were ok.
- cargo clippy --all-targets -- -D warnings -W clippy::pedantic passed.

The new tests passed. The old peekbox-imap tests passed.
