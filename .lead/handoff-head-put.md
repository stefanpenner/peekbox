# head-put handoff

Branch: head-put
Base: 35c295400307dd6dd740cdb81786c4b1e80cba6c
Code tip: 1a167de48e85fd480b73e463cab2bfee1c5f1137
This note is the next commit. It does not change the code.

Behavior is the same.
The store tests passed.
Do not land this branch.
Do not push this branch.

## Calls

`memory` `put_blob` calls `commit::head_then_put`.
`s3` `put_blob` calls the same function.
Neither function keeps a second head match.
`head_then_put` was already `pub(crate)`.
This edit does not change its body.

The conflict text stays `blob size differs`.
A size mismatch still returns that conflict.
A matching head still skips the put.
A missing head still puts the body. Replace stays false.

A lost manifest put still succeeds only after a read of the same body.
That read stays in `commit::put_new`.
This edit does not delete that read.

A confirm whose mailbox does not match the key is not a token.
`path_id` is unchanged.
`assign_uids` is unchanged.

## Proof

Toolchain: rustc 1.98.1.
Path: /Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc
CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-store.

- Before the edit, `rustcheck . --clippy` passed.
- After the edit, `rustcheck . --clippy` passed. fmt, clippy, and the crate tests were ok.
- `cargo clippy --all-targets -- -D warnings -D clippy::pedantic` passed.
