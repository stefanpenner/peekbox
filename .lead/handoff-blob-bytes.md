# blob-bytes handoff

Branch: blob-bytes
Base: 037b2ff60ffd308d3673229b02245695451595b2
Code tip: 283e7387712cf3851dab599f548477dc8be4e4b4
This note is the commit after that tip. It does not change the code.

Before the fix, a size match returned success.
`head_then_put` did not read the body.
A plant of `XXXXX` at the sha256 key of `hello` made `put_blob` return success.
`get_blob` returned `XXXXX`.

After the fix, that plant returns a conflict.
The detail is `blob body differs`.
`get_blob` still returns `XXXXX`.
A missing key still puts the body.
A different size still returns a conflict.
The detail stays `blob size differs`.

`memory` `put_blob` calls `commit::head_then_put`.
`s3` `put_blob` calls the same function.
The byte check stays in that one function.

A lost put of `hello` still returns Io on the first call.
`resolved_drops` stays 0.
The body is stored.
A retry of that same body reads it and returns success.
`resolved_drops` becomes 1.

`put_new` still compares manifest bytes.
This edit does not change `put_new`.

Tests:

- memory::tests::a_same_size_wrong_blob_is_a_conflict
- memory::tests::a_lost_blob_put_resolves_when_the_same_body_is_put_again

These tests stay true:

- memory::tests::a_lost_put_succeeds_only_after_the_same_body_is_read
- the `put_blob` drop in memory::tests::faults_cover_fail_drop_hide_and_reorder

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
RUSTC is /Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc.
The directory is crates/peekbox-store.

- `rustcheck .` failed before the fix. `put_blob` of `hello` returned Ok. The retry returned success and `resolved_drops` stayed 0.
- `rustcheck . --clippy` passed after the fix. fmt, clippy, and the crate tests were ok.
- `cargo clippy --offline --all-targets -- -D warnings -W clippy::pedantic` passed.

This edit does not change `read.rs`, `view.rs`, `s3.rs`, `resume.rs`, `catalog.rs`, docs, or spec.
`docs/STORAGE.md` still says a different size is an error.
It does not say a different body is an error.
This branch is not pushed.
Do not land this branch.
