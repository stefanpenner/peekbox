# body-fold handoff

Branch: body-fold
Base: 0dbe2cb26bcdf603f0bd6cd88e43f047487661e7
Code tip: be6d4cc99576e7f2a5e2c6afa99f781ebcfe2a0e
This note is the next commit. It does not change the code.

Test: a_folded_from_keeps_the_space in crates/peekbox-imap/src/body.rs.
Input: From: Ada, then CRLF, then one space, then Lovelace <ada@example.com>.
The value is Ada Lovelace <ada@example.com>.
The space before Lovelace stays.
Before the fix, the value was AdaLovelace <ada@example.com>.

Commands use toolchain 1.98 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-imap.

- rustcheck . --clippy passed. fmt, clippy, and the crate tests were ok.
- rustup run 1.98 cargo clippy --all-targets -- -D warnings -W clippy::pedantic passed.

The new test passed. The other peekbox-imap tests passed.
