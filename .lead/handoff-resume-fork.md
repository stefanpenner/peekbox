# resume-fork handoff

Branch: resume-borrow
Base: e587bca2c11e7ab32714ac1bb7f7ef162037b11d
Reviewed code: 116bd7eef4dc599fb9e206e953a48ca4b80180ef
Code tip: ec71ff94accb9b2cccb71cbb91e062d41dd89f33
This note is the commit after that tip. It does not change the code.

Before the fix, the probe returned Fork.
The rows on one tree are:

- snapshot seq 1 parent 0
- confirm seq 2 parent 1
- snapshot seq 3 parent 1 with no child
- snapshot seq 5 parent 1
- confirm seq 6 parent 5

The test panic was `expected the highest token, got Fork`.
`one_chain` rejected every extra snapshot.
A snapshot with no child is not confirmed.

After the fix, that probe returns token s4.
`one_chain` ignores a snapshot that has no child.
A second snapshot that has a child still returns Fork.

The confirmed delta probe still returns Fork.
The required chain still returns token s4.
Snapshot seq 3 on that chain has confirm seq 4 as its child.
A delta with no child still returns token s4.
A second confirm at parent 1 still returns Fork.
Two snapshots that each have a child still return Fork.

A mismatched account still returns s1, not evil.
A mismatched mailbox still returns s1, not evil.
The result still copies only the winning `JmapState`.

`view.rs` was not edited.

Test:

- resume::tests::a_snapshot_with_no_child_is_not_a_fork

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
RUSTC is /Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc.
The directory is crates/peekbox-store.

- rustcheck . failed before the fix. The probe returned Fork.
- rustcheck . --clippy passed after the fix. fmt, clippy, and the crate tests were ok.
- cargo clippy --offline --all-targets -- -D warnings -W clippy::pedantic passed.

The crate tests passed after the fix.
This branch is not pushed.

```
crates/peekbox-store/src/resume.rs
L0 sync_state
L1   one_tree
L2     candidates core
L2     shared_parent
L3       one_chain
L4         has_child core
```
