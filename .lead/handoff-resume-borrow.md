# resume-borrow handoff

Branch: resume-borrow
Base: 0e136eea99d60527972bd37778a3c572fa0ad331
Code tip: 7190d85a7f335528e84c2dd35e45bedbf04b46aa
This note is the commit after that tip. It does not change the code.

`sync_state` borrows each tree group.
`one_tree` borrows those rows.
`candidates` borrows the rows that can win.
The result copies only the winning `JmapState`.
No other row is copied.

The winning state stays the same.
A mismatched account does not return token evil.
A mismatched mailbox does not return token evil.
The matching token stays s1.
Fork stays false.

Tests that check that result:

- memory::tests::a_confirm_under_good_with_body_account_evil_is_not_a_token
- memory::tests::a_confirm_under_other_with_body_mailbox_box_is_not_a_token

The account confirm key is under account good. The body account is evil.
The mailbox confirm key is under mailbox other. The body mailbox is box.
The body token is evil in both tests.

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
RUSTC is /Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc.
The directory is crates/peekbox-store.

- rustcheck . passed before the borrow. fmt and the crate tests were ok.
- rustcheck . --clippy passed after the borrow. fmt, clippy, and the crate tests were ok.
- cargo clippy --all-targets -- -D warnings -W clippy::pedantic passed.

The crate tests passed before the borrow.
The crate tests passed after the borrow.
This branch is not pushed.

```
crates/peekbox-store/src/resume.rs
L0 sync_state
L1   one_tree
L2     candidates core
L2     shared_parent core
```
