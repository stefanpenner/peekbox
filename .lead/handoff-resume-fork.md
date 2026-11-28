# resume-fork handoff

Branch: resume-borrow
Base: 8a946c23d5ba71164725d1f304d938c31e1894b3
Reviewed code: e34282e5221e8e781a9960da9b68cc3e4bcc6cdb
Code tip: 116bd7eef4dc599fb9e206e953a48ca4b80180ef
This note is the commit after that tip. It does not change the code.

Before the fix, the probe returned token s6.
The rows on one tree are:

- snapshot seq 1 parent 0
- confirm seq 2 parent 1
- delta seq 3 parent 1
- confirm seq 4 parent 3
- snapshot seq 5 parent 1
- confirm seq 6 parent 5

The delta has a child, so it is confirmed.
`one_chain` did not read that delta. The test showed State s6, not Fork.

After the fix, that probe returns Fork.
`one_chain` reads the whole tree.
A delta with that parent and a child is a fork.
A delta with no child is not a fork.

The required chain still returns token s4.
That chain is snapshot seq 1 parent 0 and confirm seq 2 parent 1.
The next rows are snapshot seq 3 parent 1 and confirm seq 4 parent 3.
The same chain on tree `mailboxes` still returns token s4.
A second confirm at parent 1 still returns Fork.
Two snapshots at parent 1 still return Fork.
A delta with no child on that chain still returns token s4.

A mismatched account still returns s1, not evil.
A mismatched mailbox still returns s1, not evil.
The result still copies only the winning `JmapState`.

`view.rs` was not edited.
`a_confirmed_parent_snapshot_is_not_a_fork` in `view.rs` and `catalog.rs` was not edited.

Test:

- resume::tests::a_confirmed_delta_on_the_chain_parent_is_a_fork

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
RUSTC is /Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc.
The directory is crates/peekbox-store.

- rustcheck . failed before the fix. The probe returned token s6.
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
