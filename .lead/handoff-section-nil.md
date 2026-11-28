# section-nil handoff

Branch: section-nil
Base: a2032f1f14026af8de4a07ac8217b51b87ca2b79
Code tip: b1935ce8bf3c390f7e726ee07147e2cb89c4f46e
This note is the next commit. It does not change the code.

A missing body section is NIL. An empty body section stays an empty string.
Test: a_missing_part_is_nil_and_an_empty_body_is_empty in crates/peekbox-imap/src/fetch.rs.
The message is Subject: hi, then a blank line, and no body.
BODY[2] is `* 1 FETCH (BODY[2] NIL)`.
Before the fix, that line was `* 1 FETCH (BODY[2] "")`.
BODY[TEXT] of that message is `""`.
BODY[HEADER] still contains Subject: hi.
The folded header test a_folded_from_keeps_the_space still keeps the space.

section_bytes returns None when the section is absent.
Some empty bytes means the section is present and empty.
section_nstring writes NIL for None. It does not build an empty vector for None.

Commands use rustc 1.98.1. CARGO_TARGET_DIR is /Users/stef/.cache/cargo-target.
The directory is crates/peekbox-imap.

- rustcheck . --clippy passed. fmt, clippy, and the crate tests were ok.
- cargo clippy --all-targets -- -D warnings -W clippy::pedantic passed.

The new test passed. The other peekbox-imap tests passed.
