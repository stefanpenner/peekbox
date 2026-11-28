# envelope-once handoff

Branch: envelope-once
Base: 5c323decacc71aedbe4968de146ab6a37b4bd894
Code tip: a4204b8e8ef52c8af03a05a87511262915a66983
This note is the next commit. It does not change the code.

`envelope` parses the header block once.
Each field reads that parse.
`field_text` reads one field from the parsed list.
`header_text` still parses once when one field is enough.

A folded From header keeps the continuation space.
BODY[1.MIME] of a one-part message returns the Content-* bytes.
It does not return Subject.
A missing part is still NIL.
An empty body section is still "".

This change does not edit fetch.rs.

Before the edit, these tests passed:
- a_folded_from_keeps_the_space
- a_present_part_mime_is_the_content_header

After the edit, the same tests passed inside rustcheck.

Commands use rustc 1.98.1.
RUSTC is /Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc.
CARGO_TARGET_DIR is /Users/stef/.cache/cargo-target.
The directory is crates/peekbox-imap.

- rustcheck --clippy . passed. fmt, clippy, and the crate tests were ok.
- cargo clippy --all-targets -- -D warnings -W clippy::pedantic passed.

```
crates/peekbox-imap/src/body.rs
L0 envelope
L1   fields core
L1   field_text
```

| file | isolate | perf | read | note |
| --- | --- | --- | --- | --- |
| crates/peekbox-imap/src/body.rs | gold | gold | ok | envelope calls fields once. field_text reads that parse. |

`structure` still calls `header_text` for the encoding.
`content_type` still calls `header_text` for the type.
Those calls are not the envelope path. This change does not edit them.
