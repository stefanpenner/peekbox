# copied-checks handoff

Branch: copied-checks
Master: f362a1cc65f295d158a441e199507912dd2e0727
Code tip: 0dfc4c5ba6e650f68b07539917d268c00bcce3a4
This note is the commit after that tip. It does not change the code.

`caps` in `crates/peekbox-imap/src/session.rs` owns the capability list.
The function does not read a session.
`Session::caps` calls `caps`.
`greeting` and `capability` in `crates/peekbox/src/wire.rs` call `caps(false, true)`.
`login_ok` calls `caps(false, false)`.
The list text is the same.
No caller passes `plain` true from the gate. That branch is not back.

Earlier call sites:

- `StoreConfig::try_from_raw` calls `url_ok`.
- `Gate::miss_line` calls `missed_literal`.
- `Gate::fail_line` calls `reply_line`.

This change does not edit those calls.
Account id `ab` still loads. Account id `a/b` still fails parse.
The test is `rejects_account_id_with_slash` in `crates/peekbox-auth/src/config.rs`.
`literal_reject` is still the one `{n}` rule. `gate.rs` does not parse `{n}`.

`rustcheck --clippy .` passed in `crates/peekbox-imap` and `crates/peekbox`.
`cargo clippy --all-targets -- -D warnings -W clippy::pedantic` passed in both crates.

The rustc is 1.98.1.
`RUSTC` is `/Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc`.
`CARGO_TARGET_DIR` is `/Users/stef/.cache/cargo-target`.
This branch is not pushed.

```
crates/peekbox-imap/src/session.rs
L0 Session::caps
L1   caps core
```

```
crates/peekbox/src/wire.rs
L0 greeting
L1   caps core
L0 login_ok
L1   caps core
```
