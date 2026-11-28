# Encode failure handoff

Branch: nul-body
Base: 31096e022170a06ef5f8ffd1c9f5b5663e426056
Code tip: dc271abdf4993a47cc3c494577be662726900e80
This note is the next commit. It does not change the code.

An encode failure is NO store.
It is not OK with a NIL field.
It is not OK with no FETCH line.

The envelope probe has a Date header, From Ada, and Subject hi, a NUL byte, and there.
Before the fix, `FETCH 1 ENVELOPE` returned this reply:

```
* 1 FETCH (ENVELOPE ("Tue, 1 Jan 2020 00:00:00 +0000" NIL (("Ada" NIL "ada" "example.com")) (("Ada" NIL "ada" "example.com")) (("Ada" NIL "ada" "example.com")) NIL NIL NIL NIL NIL))
A2 OK fetch
```

After the fix, the same FETCH returns `A2 NO store`.
The reply has no NIL line.
`optional_nstring` no longer maps a present field to NIL.
An empty optional field stays NIL.
`envelope` still calls `fields` once.

The date probe stores `2026-13-01T00:00:00Z`.
EXISTS is 1.
Before the fix, `FETCH 1 INTERNALDATE` returned `A2 OK fetch` with no FETCH line.
After the fix, that FETCH returns `A2 NO store`.
`UID FETCH 1:* INTERNALDATE` also returns NO store.
It does not return a UID line and OK.

`fetch.rs` reuses `FetchFail::Nul`.
`command.rs` already maps that error to NO store.
This change does not edit `command.rs`.

A present body with a NUL byte still returns NO store.
A missing part stays NIL.
An empty body section stays "".
An envelope with no NUL still returns the subject text.
The fetch does not build an `NString` from a NUL byte.

Tests:
- `a_present_subject_nul_is_no_store` in `crates/peekbox-imap/src/fetch.rs`
- `a_bad_internal_date_is_no_store` in `crates/peekbox-imap/src/fetch.rs`
- `an_envelope_without_a_nul_returns_the_subject` in `crates/peekbox-imap/src/fetch.rs`

Commands use rustc 1.98.1.
RUSTC is `/Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc`.
CARGO_TARGET_DIR is `/Users/stef/.cache/cargo-target`.
The directory is `crates/peekbox-imap`.

- `rustcheck --clippy .` passed. fmt, clippy, and the crate tests were ok.
- `cargo clippy --offline --all-targets -- -D warnings -W clippy::pedantic` passed.

The new tests passed. The old peekbox-imap tests passed.

| file | note |
| --- | --- |
| crates/peekbox-imap/src/body.rs | A present field that is not an NString is PresentField. An empty field stays NIL. |
| crates/peekbox-imap/src/fetch.rs | PresentField and a bad internal date are FetchFail::Nul. An empty item list is the same error. |
