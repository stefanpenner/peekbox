# list-kind handoff

Branch: list-kind
Base: 4beb1c2f3420bfe47e8126023d2f47093c30f2d8
Code tip: 6919c9f53992feb61756faa6ac4ad48e8e501eb4
This note is the next commit. It does not change the code.

A mailbox list load that returns ErrorKind::Io still sends `NO store`.
The kind stays Io until store_text builds that reply.
SELECT, LIST, and STATUS use that path.
An account id still cannot contain `/`.

Test in crates/peekbox-imap/src/session/command.rs:

- list_keeps_the_store_kind_until_the_reply

Before the fix, that test saw kind None.
After the fix, the kind is Io.
The reply still contains `NO store`.
The reply does not contain `down`.

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-imap.

- rustcheck . --clippy passed. fmt, clippy, and the crate tests were ok.
- cargo clippy --all-targets -- -D warnings -W clippy::pedantic passed.

The new test passed. The other peekbox-imap tests passed.
