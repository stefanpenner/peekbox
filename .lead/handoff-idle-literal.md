# idle-literal handoff

Branch: idle-line
Base: b9237e92dcaaecf0eacb3b5b4261128f2a1e7abe
Code tip: 4dfcf634b1ce9f07cfe5f5188bed853e2573b839
This note is the next commit. It does not change the code.

A literal body does not run as a command.
During IDLE, `A2 NOOP {19+}` keeps the phase Idle and keeps the IDLE tag.
The FETCH bytes in that body do not return `Body text` and do not return `A3 OK fetch`.
The same holds for one buffer that starts with `A1 IDLE`, and for `DONE{19+}`.
A sync `{0}` after a non-sync body does not end the scan.
`A1 NOOP {19}` still runs the next command.
A later `{19+}` still hides the mail.
A line that is not DONE still gets one BAD. DONE still answers the IDLE tag with OK.

Tests in crates/peekbox-imap/tests/idle_literal.rs:

- a_non_sync_body_during_idle_is_not_a_command
- one_idle_buffer_does_not_run_the_literal_body
- a_done_literal_does_not_run_the_body
- a_sync_zero_in_a_non_sync_tail_is_not_a_command
- a_sync_zero_after_a_split_body_is_not_a_command
- a_later_non_sync_header_still_hides_the_mail
- a_leading_sync_header_still_runs_the_next_command

Before the fix, the IDLE probes answered `A3 BAD command unknown`.
The `{0}` probes returned `Body text` and `A3 OK fetch`.
After the fix, those probes do not return the mail.

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
RUSTC is /Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc.
The directory is crates/peekbox-imap.

- rustcheck . --clippy passed. fmt, clippy, and the crate tests were ok.
- cargo clippy --all-targets -- -D warnings -W clippy::pedantic passed.

The new tests passed. The old peekbox-imap tests passed.
