# list-contract handoff

Branch: list-contract
Base: 6c3fd64112efb7698b1f7f4b472186308cee52da
Code tip: 664fe770fda8c42c1e0419a73be37ff20206f275
This note is the next commit. It does not change the code.

Do not land this branch.
Do not push this branch.

## Behavior

A mailbox list row has `id`, `name`, `role`, and `parent`.
`parent` is a mailbox id or null.
A row with no `parent` key is an error.
`role` is `inbox`, `archive`, `drafts`, `sent`, `junk`, `trash`, or null.
Any other role is an error.
A list object has no `uidnext`.
A list that contains `uidnext` is an error.
An unknown key is an error.
`deny_unknown_fields` stays.

A contact object has no `uidnext` and no `uidvalidity`.
Either key is an error.
An unknown key is an error.

`MailboxRow` has `parent`.
Each old constructor sets `parent` to `None`.
Name logic is unchanged.
Fetch logic is unchanged.
`memory.rs` only adds `parent: None`.
No uid value changed.

An inbox commit clears only a role that is inbox and whose id is not the new inbox.
An archive role stays archive.
A sent role stays sent.
At most one row has role inbox.
A second inbox on another id becomes null.

The server load of a mailbox list counts each rejected list document and each rejected contact document.
The series is `peekbox_store_rejected_docs_total`.
The labels are `kind` and `reason`.
`kind` is `list` or `contact`.
The server logs one warning.
The warning has the key.
The warning does not have the body.

The resume chain rule is unchanged.
The blob GET rule is unchanged.

## Tests

- `catalog::tests::an_inbox_commit_keeps_an_archive_role`
- `catalog::tests::a_rejected_contact_keeps_kind_contact`
- `store::tests::a_rejected_contact_adds_one_and_logs_the_key`
- `catalog::tests::a_list_with_uidnext_is_an_error_and_archive_parses`
- `catalog::tests::a_rejected_list_doc_keeps_its_key_and_reason`
- `catalog::tests::docs_vectors_parse`
- `store::tests::a_rejected_list_doc_adds_one_and_logs_the_key`
- `tests::render_lists_each_documented_name`

Before this repair, an inbox commit set the archive role to null.
After this repair, the archive role stays archive.
A list with `uidnext` is still an error.
The detail is `uidnext`.

## Proof

The rustc is 1.98.1.
`RUSTC` is `/Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc`.
`CARGO_TARGET_DIR` is `/Users/stef/.cache/cargo-target`.

`rustcheck --clippy crates/peekbox-store` passed.
The output was `PASS  fmt ok · clippy ok · test ok (crates/peekbox-store)`.
`rustcheck --clippy crates/peekbox` passed.
The output was `PASS  fmt ok · clippy ok · test ok (crates/peekbox)`.

`cargo clippy --offline --all-targets -- -D warnings -W clippy::pedantic` passed in those two crates.

This branch is not pushed.

```
crates/peekbox-store/src/catalog.rs
L0 load_mailbox_list
L1   load_lists
L2     parse_list core
L0 parse_list
L1   check_list core
L0 commit_mailbox_list
L1   merge_rows core

crates/peekbox/src/store.rs
L0 load_mailbox_list
L1   note_rejected
L2     inc_rejected_doc core
```
