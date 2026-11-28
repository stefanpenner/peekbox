# commit-parse handoff

Branch: commit-parse
Base: 0e136eea99d60527972bd37778a3c572fa0ad331
Code tip: 1c1272ad4f7b1be68f8a71447fe52ebe8423f881
This note is the next commit. It does not change the code.

Behavior is the same.
The store tests passed.
Do not land this branch.
Do not push this branch.

## One parse

`classify` parses each stored body once.
That parse is `commit.rs:414`.
`classify` keeps the manifest.
`mailbox` passes the kept manifests to `read_kept`.
`read_kept` is `view.rs:92`.
`read_kept` does not parse the body.

The generation check stays.
The blob size check stays.
`reader_keeps` stays.

`prune` reads each `jmap_id` from those manifests.
`prune` does not parse the body again.

The read path still calls `read_chain`.
`read_chain` at `view.rs:214` still parses a body for that path.
The commit path does not call `read_chain`.

A linear chain does not set fork.
A real fork still sets fork.
Wire uid order stays first-seen.

A lost manifest put still succeeds only after a read of the same body.
That read stays in `commit::put_new` at `commit.rs:268`.
This edit does not delete that read.

## Proof

Toolchain: rustc 1.98.1.
Path: /Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc
CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-store.

- Before the edit, `rustcheck --clippy .` passed.
- After the edit, `rustcheck --clippy .` passed. fmt, clippy, and the crate tests were ok.
- `cargo clippy --all-targets -- -D warnings -D clippy::pedantic` passed.
- `view::tests::read_kept_matches_the_chain_from_the_same_bodies` passed.
- `view::tests::snapshot_and_delta_are_visible_and_not_a_fork` passed.
- `view::tests::two_complete_confirms_that_share_a_parent_are_a_fork` passed.
- `memory::tests::a_lost_put_succeeds_only_after_the_same_body_is_read` passed.
