# list-contract handoff

Branch: list-contract
Base: 6c3fd64112efb7698b1f7f4b472186308cee52da
Code tip: f4de7b614a2d15b07214e28e3d2953e7177e7bbb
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

The server load of a mailbox list counts each rejected document.
The series is `peekbox_store_rejected_docs_total`.
The labels are `kind` and `reason`.
`kind` is `list`.
The server logs one warning.
The warning has the key.
The warning does not have the body.
The server does not load contacts.
A bad contact is still a parse error.
That error does not reach this counter.

The resume chain rule is unchanged.
The blob GET rule is unchanged.

## Tests

- `catalog::tests::a_list_with_uidnext_is_an_error_and_archive_parses`
- `catalog::tests::a_rejected_list_doc_keeps_its_key_and_reason`
- `catalog::tests::docs_vectors_parse`
- `store::tests::a_rejected_list_doc_adds_one_and_logs_the_key`
- `tests::render_lists_each_documented_name`

Before the edit, the archive body failed.
The error detail was `mailbox list json`.
After the edit, that test passes.
A list with `uidnext` is still an error.
The detail is `uidnext`.

## Proof

The rustc is 1.98.1.
`RUSTC` is `/Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc`.
`CARGO_TARGET_DIR` is `/Users/stef/.cache/cargo-target`.

`rustcheck --clippy crates/peekbox-store` passed.
The output was `PASS  fmt ok · clippy ok · test ok (crates/peekbox-store)`.
`rustcheck --clippy crates/peekbox-metrics` passed.
The output was `PASS  fmt ok · clippy ok · test ok (crates/peekbox-metrics)`.
`rustcheck --clippy crates/peekbox` passed.
The output was `PASS  fmt ok · clippy ok · test ok (crates/peekbox)`.
`rustcheck --clippy crates/peekbox-imap` passed.
The output was `PASS  fmt ok · clippy ok · test ok (crates/peekbox-imap)`.

`cargo clippy --offline --all-targets -- -D warnings -W clippy::pedantic` passed in each of those crates.

This branch is not pushed.

```
crates/peekbox-store/src/catalog.rs
L0 load_mailbox_list
L1   load_lists
L2     parse_list core
L0 parse_list
L1   check_list core

crates/peekbox/src/store.rs
L0 load_mailbox_list
L1   note_rejected
L2     inc_rejected_doc core
```
