# NUL body handoff

Branch: nul-body
Base: 23f21c2429191ec9d159153c181eed66440fa772
Code tip: 24c1d759b669800a9ec97463e35a82ed5b8608d1
This note is the next commit. It does not change the code.

A present message whose bytes contain a NUL byte does not become NIL.
The fetch does not panic.
The tagged reply is NO store.

The probe bytes are Subject: hi, then CRLF CRLF, then Hi, a NUL byte, and there.
Before the fix, `FETCH 1 BODY[]` returned this reply:

```
* 1 FETCH (BODY[] NIL)
A2 OK fetch
```

After the fix, the same FETCH returns `A2 NO store`.
The reply has no NIL line.
The reply has no BAD line.
`RFC822` and `RFC822.TEXT` also return NO store.

`NString` cannot store a NUL byte.
`fetch.rs` checks the bytes before it builds an `NString`.
A NUL returns `FetchFail::Nul`.
`command.rs` maps that case to NO store.
`FetchFail::Bad` stays BAD command unknown.
A BINARY item uses `FetchFail::Bad`.

A missing part stays NIL.
An empty body section stays "".
An 8-bit byte that is not NUL still returns the body.
`BODY[1.MIME]` still returns the Content-* bytes.
`BODY[HEADER]` of the probe still returns Subject: hi.
ENVELOPE still parses the header block once.
This change does not edit `body.rs`.

Tests:
- `a_present_body_with_a_nul_is_no_store` in `crates/peekbox-imap/src/session/command.rs`
- `a_present_nul_is_a_store_error_and_binary_stays_bad` in `crates/peekbox-imap/src/fetch.rs`
- `an_8bit_byte_returns_the_body` in `crates/peekbox-imap/src/fetch.rs`

Commands use rustc 1.98.1.
RUSTC is `/Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc`.
CARGO_TARGET_DIR is `/Users/stef/.cache/cargo-target`.
The directory is `crates/peekbox-imap`.

- `rustcheck --clippy .` passed. fmt, clippy, and the crate tests were ok.
- `cargo clippy --offline --all-targets -- -D warnings -W clippy::pedantic` passed.

The new tests passed. The old peekbox-imap tests passed.

| file | note |
| --- | --- |
| crates/peekbox-imap/src/fetch.rs | A NUL in present bytes is FetchFail::Nul. Other fetch errors stay FetchFail::Bad. |
| crates/peekbox-imap/src/session/command.rs | FetchFail::Nul is NO store. FetchFail::Bad is BAD command unknown. |
