# catalog-account handoff

Branch: store-taste
Base: 35c295400307dd6dd740cdb81786c4b1e80cba6c
Code tip: 593e28da3c0e5e8015d3c3f0fc8e921e75eb43f5
This note is the next commit. It does not change the code.

A list or contact confirm whose account does not match the key is not a resume token.
It does not rename the inbox.
fork stays false.

The check is in body_matches_key.
The body account must equal the account argument.
resume_heads, load_lists, and load_contacts call that check.
Only catalog.rs changed.

## Proof

Before the fix, the list test showed name Pwned.
Before the fix, the contact test returned email evil.

After the fix, both tests return email s1.
The inbox name stays Inbox.
fork stays false.

A mail confirm whose account does not match the key still returns s1.
A mail confirm whose mailbox does not match the key still returns s1.
Wire uid of c91ff961dafb8451 stays 4033028291.

Toolchain: rustc 1.98.1.
CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-store.

- rustcheck --clippy crates/peekbox-store passed. fmt, clippy, and the crate tests were ok.
- cargo clippy --manifest-path crates/peekbox-store/Cargo.toml --all-targets -- -D warnings -D clippy::pedantic passed.
- catalog::tests::a_list_confirm_under_good_with_body_account_evil_is_not_a_token passed.
- catalog::tests::a_contact_confirm_under_good_with_body_account_evil_is_not_a_token passed.
- memory::tests::a_confirm_under_good_with_body_account_evil_is_not_a_token passed.
- memory::tests::a_confirm_under_other_with_body_mailbox_box_is_not_a_token passed.
- view::tests::a_later_key_keeps_the_older_id_wire_uid passed.

Do not land this branch.
Do not push this branch.
