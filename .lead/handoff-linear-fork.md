# linear-fork handoff

Branch: linear-fork
Base: 413a24a9382580de4d5e6550ad0196cc3338d4a0
Code tip: c2778c667928053ae1622014a885ea3994f1f4e5
This note is the next commit. It does not change the code.

One writer chain does not set fork.
An older snapshot that is the parent of the newest snapshot is not a fork.
A real fork still sets fork.

Tests:

- view::tests::a_confirmed_parent_snapshot_is_not_a_fork
- catalog::tests::a_confirmed_parent_snapshot_is_not_a_fork

The mail view fork is false. The mailbox list fork is false. The rows stay.

Before the fix, both tests saw fork true.
After the fix, both tests see fork false.

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-store.

- rustcheck crates/peekbox-store --clippy passed. fmt, clippy, and the crate tests were ok.
- cargo clippy --manifest-path crates/peekbox-store/Cargo.toml --all-targets -- -D warnings -W clippy::pedantic passed.

The new tests passed. The other peekbox-store tests passed.
