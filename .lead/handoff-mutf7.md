# mutf7 handoff

Branch: mutf7-e2e
Base: c09b694169ed15ad664778332593c53584997537
Code tip: 23a1d0ee0c020a70ad31ab6bcfd5ab6d772dc77f
This note is the next commit. It does not change the code.

Do not land this branch.
Do not push this branch.

## Behavior

LIST encodes the mailbox name as modified UTF-7.
An ASCII name such as Sent stays Sent.
The character & is encoded as &-.
A non-ASCII name is an ampersand, modified base64, and a hyphen.
The stored leaf stays the UTF-8 name.
The first row named Sent still keeps that leaf.
A later row with that leaf still gets free_leaf.

SELECT, EXAMINE, LIST, LSUB, and STATUS decode the name before lookup.
SELECT INBOX still opens the mailbox whose role is inbox.
A bad encoding returns NO.
The reply text is `bad encoding`.
A bad encoding does not panic.

## Tests

- `session::command::tests::list_encodes_eacute_and_select_of_that_form_opens_it`
- `session::command::tests::a_bad_mailbox_encoding_returns_no`
- `names::tests::modified_utf7_keeps_ascii_and_encodes_the_rest`
- `names::tests::a_bad_modified_utf7_name_is_none`
- `names::tests::a_non_ascii_leaf_stays_the_stored_name`
- `names::tests::the_second_row_with_the_same_leaf_gets_free_leaf`
- `session::command::tests::select_inbox_opens_the_role_not_a_mailbox_named_inbox`

Before the fix, LIST sent é as a raw UTF-8 literal.
The line was `{2}` and then the character é.
SELECT of `&AOk-` returned no mailbox.
After the fix, LIST sends `&AOk-`.
SELECT of `&AOk-` opens that mailbox.
FETCH returns the mail from that mailbox.

## Proof

The rustc is 1.98.1.
`RUSTC` is `/Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc`.
`CARGO_TARGET_DIR` is `/Users/stef/.cache/cargo-target`.

`rustcheck --clippy .` passed in `crates/peekbox-imap`.
The output was `PASS  fmt ok · clippy ok · test ok (.)`.
`cargo clippy --offline --all-targets -- -D warnings -W clippy::pedantic` passed in that crate.

This branch is not pushed.

```
crates/peekbox-imap/src/session/command.rs
L0 list
L1   wildcard_text
L2     decode_wire core
L1   list_data
L2     encode_wire core
L0 select
L1   mailbox_text
L2     decode_wire core
L0 status
L1   mailbox_text
L2     decode_wire core
L1   encode_wire core
```
