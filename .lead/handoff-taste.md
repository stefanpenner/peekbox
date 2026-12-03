# taste handoff

Branch: taste-e2e
Base: afaf2e1451a06b38b93c1656c7af7a24588062b2
Code commit: ff1147c0b252123d46abea4e78f37700e62f2f67
This note is the next commit. It does not change the code.

Do not land this branch.
Do not push this branch.

## Repairs

The list cache returns the stored list until `idle_poll` ends.
The default is 30 seconds.
A cache hit does not LIST.
Loss of the cache does not change the view.

One hello entry helper lives in `test_state.rs`.
The view, cache, merge, and commit tests call it.
Each manifest wrapper stays in its test.

`mark_confirmed` collects the parent sequences once.
The list loader and the contact loader do the same.
The confirmed set stays the same.

`manifest_ids` borrows each `jmap_id`.
`pin_lost` keeps the same result.

`structure` parses the header block once.

## Files

- docs/STORAGE.md
- crates/peekbox-store/src/test_state.rs
- crates/peekbox-store/src/view.rs
- crates/peekbox-store/src/catalog.rs
- crates/peekbox-store/src/read.rs
- crates/peekbox-store/src/cache.rs
- crates/peekbox-store/src/merge.rs
- crates/peekbox-store/src/commit.rs
- crates/peekbox-imap/src/body.rs

## Proof

The rustc is 1.98.1.
`RUSTC` is `/Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc`.
`CARGO_TARGET_DIR` is `/Users/stef/.cache/cargo-target`.

`rustcheck --clippy crates/peekbox-store` passed.
The output was `PASS  fmt ok · clippy ok · test ok (crates/peekbox-store)`.

`rustcheck --clippy crates/peekbox-imap` passed.
The output was `PASS  fmt ok · clippy ok · test ok (crates/peekbox-imap)`.

TLC did not run.

This branch is not pushed.
