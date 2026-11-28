# server-dead handoff

Branch: server-dead
Base: 5c323decacc71aedbe4968de146ab6a37b4bd894
Code tip: 0ccebafdf3c8d81e81f2320d72646cc296f4d19f
This note is the next commit. It does not change the code.

The test policy lives in one function.
The file is crates/peekbox-imap/src/session/command/tests/test_policy.rs.
`mailbox` and `open_store` in command.rs call `test_policy::policy`.
The integration `open_store` calls the same function.
The three old policy bodies were the same.

`poll_idle` returns the bytes from `exists_result`.
`exists_result` returns `Vec<u8>`.
The success arm still returns the EXISTS bytes.
A store error still uses `idle_reply`.
The `Err(())` arm is gone.
`idle_store_error` had only that caller. The function is gone.

IDLE with no mailbox still returns BAD not selected.
That command does not enter Idle.
A line that is not DONE still stays in Idle.
The pin check stays.
Keyword Seen still does not match `\Seen`.

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-imap.

- Before the edit, `rustcheck . --clippy` passed.
- After the edit, `rustcheck . --clippy` passed. fmt, clippy, and the crate tests were ok.
- `cargo clippy --all-targets -- -D warnings -W clippy::pedantic` passed.
