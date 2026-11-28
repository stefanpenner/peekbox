# needs-auth handoff

Branch: needs-auth
Base: 0e136eea99d60527972bd37778a3c572fa0ad331
Code tip: db570b5c1845126ca8cad74f1a04c2c2700c9380
This note is the next commit. It does not change the code.

`needs_auth` in `crates/peekbox-imap/src/session/command.rs` owns the pre-auth command list.
The gate in `crates/peekbox/src/gate.rs` calls that function.
The list allows CAPABILITY, NOOP, LOGOUT, LOGIN, AUTHENTICATE, and ID.
The old gate copy did not name ID.
The gate returns the ID reply before it calls `needs_auth`.
ID before login stays allowed.

A write is checked before `needs_auth`.
A write stays `NO [READ-ONLY] read-only`.

`pin_of` returns a borrow of the selected pin.
`status` passes that borrow to `load_view`.
`exists_bytes` borrows `Selected`.
`load_view` borrows the pin.
Neither function clones the pin.

SELECT INBOX opens the role inbox.
A present NUL byte returns NO store.
No test was weakened.

`command` is a private module.
`session.rs` exports `needs_auth` from that module.
`lib.rs` exports the same name.
The gate cannot call the function without that export.

Before the edit, `rustcheck .` passed in `crates/peekbox-imap` and `crates/peekbox`.
After the edit, `rustcheck --clippy .` passed in both crates.
`cargo clippy --all-targets -- -D warnings -W clippy::pedantic` passed in both crates.

The rustc is 1.98.1.
`RUSTC` is `/Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc`.
`CARGO_TARGET_DIR` is `/Users/stef/.cache/cargo-target`.
This branch is not pushed.

```
crates/peekbox-imap/src/session/command.rs
L0 dispatch
L1   is_write core
L1   needs_auth core
L0 status
L1   pin_of
L1   load_view core
L0 exists_bytes
L1   load_view core
```

```
crates/peekbox/src/gate.rs
L0 dispatch
L1   id_reply core
L1   is_write core
L1   needs_auth core
```
