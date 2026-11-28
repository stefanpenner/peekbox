# read-once handoff

Branch: read-once
Base: 037b2ff60ffd308d3673229b02245695451595b2
Code tip: 5b9e0af6b2b9b2e7fd4a55c52d16714e69efa8b9
This note is the next commit. It does not change the code.

Behavior is the same.
The store tests passed.
Do not land this branch.
Do not push this branch.

## One parse

`mailbox` parses each stored body once.
That parse is `parse_bodies` at `read.rs:74`.
`blob_sizes` reads those manifests.
`blob_sizes` does not parse the body.
`mailbox` keeps a body only when `reader_keeps` is true.
`mailbox` passes the kept manifests to `read_kept`.
`read_kept` is `view.rs:92`.
`read_kept` does not parse the body.

The hash check stays.
The seq check stays.
The account check stays.
The blob size check stays.
An invalid body is skipped.
A lost blob fails the size check.

`path_id("a/b")` and the token `x612f62` share one key.
A read of `a/b` keeps that body.
A read of `x612f62` does not keep that body.

The view fork stays the same.
The wire uid stays the same.
The entries stay the same.

The commit path parses once and calls `read_kept`.
This change does not edit the commit path.
`visible_view` parses a raw body.
The mailbox path does not call `visible_view`.

## Proof

Toolchain: rustc 1.98.1.
Path: /Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc
CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-store.

Before the edit, `read::tests::mailbox_parses_each_stored_body_once` failed.
The parse count was 16.
The body count was 8.

After the edit:

- `rustcheck --clippy .` passed. fmt, clippy, and the crate tests were ok.
- `cargo clippy --offline --all-targets -- -D warnings -W clippy::pedantic` passed.
- `read::tests::mailbox_parses_each_stored_body_once` passed.

```
crates/peekbox-store/src/read.rs
L0 mailbox
L1   load_stable
L1   parse_bodies core
L1   blob_sizes
L1   kept_manifests
L2     reader_keeps core
L1   read_kept core
```

| file | isolate | perf | read | note |
| --- | --- | --- | --- | --- |
| crates/peekbox-store/src/read.rs | gold | gold | gold | One parse. Then `read_kept`. |
| crates/peekbox-store/src/manifest.rs | gold | gold | — | Test counter only. Production parse stays the same. |
| crates/peekbox-store/src/view.rs | ok | ok | ok | Not edited. `read_kept` does not parse. |
