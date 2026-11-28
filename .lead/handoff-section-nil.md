# section-nil handoff

Branch: section-nil
Base: 6f33812314c865f86bc5d58714288c519ae0d702
Code tip: 291155bade703ec570fc595ca63305977aa0b072
This note is the next commit. It does not change the code.

BODY[1.MIME] returns the MIME header when part 1 exists. NIL means the section does not exist.
Test: a_present_part_mime_is_the_content_header in crates/peekbox-imap/src/fetch.rs.
The raw bytes are Content-Type: text/plain, then Subject: hi, then a blank line.
The FETCH line contains Content-Type: text/plain. It does not contain Subject.
Before the fix, the line was * 1 FETCH (BODY[1.MIME] NIL).
A message with no Content field still has part 1. BODY[1.MIME] is "".
BODY[2] stays * 1 FETCH (BODY[2] NIL). BODY[2.MIME] stays NIL.
BODY[TEXT] of an empty body stays "".
The folded header test a_folded_from_keeps_the_space still keeps the space.

section_bytes returns None only when the section is absent.
Some empty bytes means the section is present and empty.
section_nstring writes NIL for None. It writes the MIME bytes for part 1.

Commands use rustc 1.98.1. RUSTC is that rustc. CARGO_TARGET_DIR is /Users/stef/.cache/cargo-target.
The directory is crates/peekbox-imap.

- rustcheck --clippy . passed. fmt, clippy, and the crate tests were ok.
- cargo clippy --all-targets -- -D warnings -W clippy::pedantic passed.

The new test passed. The old peekbox-imap tests passed.
