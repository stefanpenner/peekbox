# FETCH NUL handoff

Branch: fetch-nul-e2e
Base: 871c045cb058578add38a55a84c97109f55dcf10
Code tip: 89e92e3697cc2772cd325f7e757c0c5a63bba057
Doc commit: 3c225f1477ea967b6d4ddce41687bb82bc8a068f
Range code: 9611943ec17bd2102a15abb1704e60f49b07b38a
This note is the next commit. It does not change the code.

A FETCH of several messages returns the good messages.
One bad message does not erase the others.

`BODY[]` and `RFC822` replace each NUL byte with the byte `0x80`.
The length stays the same.
`RFC822.SIZE` stays the stored size.
`BINARY` and `BINARY.PEEK` are in the capability list.
`BINARY.PEEK[]` returns the exact bytes, including each NUL, as a literal8.
The form is `~{n}`.

A missing part stays NIL.
An empty section stays empty.
`RFC822.TEXT` and `BODY[TEXT]` still return NO store when the bytes contain a NUL.
That failure does not drop the other messages.
An ENVELOPE field that cannot be encoded returns NO store for that item.
The other items of that message stay.
The other messages stay.
A bad internal date returns NO store for that message.
The other messages stay.

The range probe stores three messages.
The middle body is `Subject: two`, then CRLF CRLF, then `Hi`, a NUL byte, and `there`.
The view sorts by synthetic uid, so the NUL message is not always sequence 2.
Before the fix, `FETCH 1:3 (BODY[] RFC822.SIZE)` returned only this line:

```
A2 NO store
```

After the fix, the same FETCH returns three FETCH lines and `A2 OK fetch`.
The first and third bodies are unchanged.
The middle `BODY[]` contains `0x80` in place of the NUL.
The literal length matches the stored size.
`FETCH 1:3 BINARY.PEEK[]` returns `~{n}` and the raw middle bytes, including the NUL.

`NString` still cannot store a NUL byte.
`body.rs` replaces each NUL before `BODY[]` and `RFC822` build an `NString`.
`fetch.rs` writes each good message before it records a store failure.
`command.rs` sends those lines, then `NO store`, when any message failed.
`FetchFail::Bad` stays BAD command unknown.

A missing `BINARY` section stays NIL. The tag stays OK.
A missing `BINARY.SIZE` section is also NIL.
It does not return NO store.
The codec size is a number, so `fetch.rs` writes that NIL on the wire.
This change does not decode base64.

`docs/IMAP.md` lists `BINARY` and `BINARY.PEEK` in the capability list.
The same note lists `BINARY[section]` and `BINARY.PEEK[section]` as FETCH items.

Tests:
- `a_middle_nul_body_does_not_fail_the_range` in `crates/peekbox-imap/src/fetch.rs`
- `a_middle_text_nul_does_not_drop_the_other_messages` in `crates/peekbox-imap/src/fetch.rs`
- `an_envelope_nul_does_not_fail_the_other_messages` in `crates/peekbox-imap/src/fetch.rs`
- `a_bad_internal_date_does_not_fail_the_other_messages` in `crates/peekbox-imap/src/fetch.rs`
- `a_present_nul_is_masked_in_body_and_text_stays_a_store_error` in `crates/peekbox-imap/src/fetch.rs`
- `a_body_nul_is_masked_and_text_nul_is_no_store` in `crates/peekbox-imap/src/session/command.rs`
- `a_missing_binary_size_is_nil` in `crates/peekbox-imap/src/fetch.rs`

Commands use rustc 1.98.1.
RUSTC is `/Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc`.
CARGO_TARGET_DIR is `/Users/stef/.cache/cargo-target`.
The directory is `crates/peekbox-imap`.

- `rustcheck --clippy .` passed. fmt, clippy, and the crate tests were ok.
- `cargo clippy --offline --all-targets -- -D warnings -W clippy::pedantic` passed for the range fix.
- `rustcheck --clippy .` passed again for the missing `BINARY.SIZE` fix.

The new tests passed. The old peekbox-imap tests passed.

| file | note |
| --- | --- |
| crates/peekbox-imap/src/body.rs | `mask_nul` replaces each NUL with `0x80`. The length stays the same. |
| crates/peekbox-imap/src/fetch.rs | A bad message does not erase the range. `BODY[]` masks NUL. `BINARY.PEEK[]` is a literal8. A missing `BINARY.SIZE` is NIL. |
| docs/IMAP.md | The capability list and the FETCH item list include `BINARY` and `BINARY.PEEK`. |
| crates/peekbox-imap/src/session/command.rs | A store failure sends the good FETCH lines, then `NO store`. |
| crates/peekbox-imap/src/session.rs | The capability list includes `BINARY` and `BINARY.PEEK`. |
