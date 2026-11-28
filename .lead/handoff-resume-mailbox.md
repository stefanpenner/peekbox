# resume-mailbox handoff

Branch: resume-mailbox
Base: 5c323decacc71aedbe4968de146ab6a37b4bd894
Code tip: ee2c15a3c9cd888a40e481031fc90980fb8cda30
This note is the next commit. It does not change the code.

mail_rows skips a confirm when the path id of the body mailbox is not the mailbox segment of the key.
That confirm does not become a resume token.
The mailbox view does not change. Fork stays false.
The wire uid of c91ff961dafb8451 stays 4033028291. Prune is unchanged.

Test:

- memory::tests::a_confirm_under_other_with_body_mailbox_box_is_not_a_token

The confirm key is under mailbox other. The body mailbox is box. The parent is the real confirm seq. The body token is evil.
Before the fix, sync_state returned token evil.
After the fix, sync_state returns token s1.
read_mailbox on box has 1 entry and fork is false.
read_mailbox on other has 0 entries.

A mail confirm whose account does not match the key does not return token evil.
The matching token stays s1.
That test is memory::tests::a_confirm_under_good_with_body_account_evil_is_not_a_token.

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-store.

- rustcheck . passed. fmt and the crate tests were ok.
- rustcheck . --clippy passed. fmt, clippy, and the crate tests were ok.
- cargo clippy --manifest-path crates/peekbox-store/Cargo.toml --all-targets -- -D warnings -W clippy::pedantic passed.

The new test passed. The old resume test passed. The other peekbox-store tests passed.
