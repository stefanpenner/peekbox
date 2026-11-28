# resume-fork handoff

Branch: resume-borrow
Base: 31096e022170a06ef5f8ffd1c9f5b5663e426056
Code tip: 2592238ee9d63c260577319e9db0b2db7a6ce55a
This note is the commit after that tip. It does not change the code.

Before the fix, `sync_state` returned Fork for one chain.
The rows were snapshot seq 1 parent 0, confirm seq 2 parent 1, snapshot seq 3 parent 1, and confirm seq 4 parent 3.
The test panic was `expected the highest token, got Fork`.

After the fix, that chain returns token s4.
The same chain on tree `mailboxes` returns token s4.
A second confirm at parent 1 returns Fork.
Two snapshots at parent 1 return Fork.
One confirm and the next snapshot are one chain. The snapshot seq is higher.

`a_confirmed_parent_snapshot_is_not_a_fork` in `view.rs` was not edited.
The same test in `catalog.rs` was not edited.
The same rows in `resume.rs` return token s2.

A mismatched account still returns s1, not evil.
A mismatched mailbox still returns s1, not evil.
The result still copies only the winning `JmapState`.

Tests:

- resume::tests::a_linear_snapshot_chain_is_not_a_fork
- resume::tests::a_confirmed_parent_snapshot_is_not_a_fork
- memory::tests::a_confirm_under_good_with_body_account_evil_is_not_a_token
- memory::tests::a_confirm_under_other_with_body_mailbox_box_is_not_a_token

`docs/STORAGE.md` still says two candidates that share a parent are a fork.
This change does not edit that file.
The chain pair is the exception.

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
RUSTC is /Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc.
The directory is crates/peekbox-store.

- rustcheck . failed before the fix. One test returned Fork.
- rustcheck . --clippy passed after the fix. fmt, clippy, and the crate tests were ok.
- cargo clippy --all-targets -- -D warnings -W clippy::pedantic passed.

The crate tests passed after the fix.
This branch is not pushed.

```
crates/peekbox-store/src/resume.rs
L0 sync_state
L1   one_tree
L2     candidates core
L2     shared_parent
L3       one_chain core
```
