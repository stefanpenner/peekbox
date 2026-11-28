# idle-line handoff

Branch: idle-line
Base: a2032f1f14026af8de4a07ac8217b51b87ca2b79
Code tip: adc5a1b0237fcdae3db0a0fa7c4674f5c1fadf1b
This note is the next commit. It does not change the code.

A line that is not DONE does not end IDLE.
The phase stays Idle.
The IDLE tag stays set.
That line gets one BAD.
DONE still ends IDLE.
DONE answers the IDLE tag with OK.

Test in crates/peekbox-imap/tests/idle_line.rs:

- a_line_that_is_not_done_keeps_idle

The test enters IDLE, sends `B1 NOOP`, and checks `idling` and `idle_tag`.
Before the fix, NOOP set the phase to Auth and cleared the IDLE tag.
The reply was `B1 BAD command unknown`.
After the fix, the phase stays Idle and the tag stays `A2`.
DONE then returns `A2 OK`.

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-imap.

- rustcheck . --clippy passed. fmt, clippy, and the crate tests were ok.
- cargo clippy --all-targets -- -D warnings -W clippy::pedantic passed.

The new test passed. The other peekbox-imap tests passed.
