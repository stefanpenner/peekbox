# quote-addr handoff

Branch: quote-addr
Base: 037b2ff60ffd308d3673229b02245695451595b2
Code tip: abeeb7b6b4719ad34d13e753f60fddbfda5cda56
This note is the next commit. It does not change the code.

Test: `a_quoted_comma_in_from_is_one_address` in `crates/peekbox-imap/src/body.rs`.
Input: From: "Smith, Ada" <ada@example.com>.
The header is one address.
The mailbox is ada.
The host is example.com.
The display name is Smith, Ada.
The comma stays in the display name.
Sender and reply-to copy that one address.
Before the fix, the From list had two addresses.
The test requires one address.

Sender and reply-to use the same split.
Test: `a_quoted_comma_in_sender_and_reply_to_is_one_address`.
From is Bob <bob@example.com>.
Sender and Reply-To are "Smith, Ada" <ada@example.com>.
Each of those two fields is one address.
The mailbox is ada.
The host is example.com.
The display name keeps the comma.

Two plain addresses still split.
Ada <ada@example.com>, Bob <bob@example.com> is two addresses.
A comma inside angle brackets stays in that address.
Ada <not,split@example.com>, Bob <bob@example.com> is two addresses.
The first mailbox is not,split.

A quoted string uses double quotes.
A backslash inside quotes escapes the next byte.
Test: `an_escaped_quote_keeps_the_comma_in_one_address`.
Input: "Smith\", Ada" <ada@example.com>.
That header is one address.
A backslash outside quotes does not hide a comma.
Ada <ada@example.com>\, Bob <bob@example.com> is still two addresses.

A present NUL in the quoted name makes `envelope` return an error.
`fetch.rs` still maps that error to NO store.
A missing part stays NIL.
An empty section stays empty.
The old tests still pass:
- `a_present_subject_nul_is_no_store`
- `a_present_body_with_a_nul_is_no_store`
- `a_missing_part_is_nil_and_an_empty_body_is_empty`

`split_addresses` tracks quotes and angle depth.
It does not split at a comma inside a quoted string.

Commands use rustc 1.98.1.
RUSTC is `/Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc`.
CARGO_TARGET_DIR is `/Users/stef/.cache/cargo-target`.
The directory is `crates/peekbox-imap`.

- `rustcheck --clippy .` passed. fmt, clippy, and the crate tests were ok.
- `cargo clippy --offline --all-targets -- -D warnings -W clippy::pedantic` passed.

The new tests passed. The other peekbox-imap tests passed.
