# catalog-shape handoff

Branch: catalog-shape
Base: 0e136eea99d60527972bd37778a3c572fa0ad331
Code tip: fd6a286ae73112817d4d4a677d4c382566ab71a6
This note is the next commit. It does not change the code.

Behavior is the same.
Do not land this branch.
Do not push this branch.

## Calls

`check_kind_state` calls `Manifest::check_shape`.
The header on that call is fixed.
`v` is 1. `seq` is 1. `parent` is 0.
`uidvalidity` is 1. `uidnext` is 1.
The account value is `a`. The mailbox value is `m`.
Those two values only satisfy the non-empty rule.
`check_shape` receives no expected account.
The call does not read the list account or the contact account.
A bad kind or a bad state still returns the same error.
A valid kind and state still pass.
The call clones the state into the manifest.

`canon_list` and `canon_contact` call `manifest::state_value`.
The state JSON object in catalog.rs is deleted.

`RawList` and `RawContact` use `manifest::json_state`.
They use `manifest::RawState`.
The state JSON body in catalog.rs is deleted.

`parse_kind` calls `Kind::parse`.
The kind match in catalog.rs is deleted.

No function body in manifest.rs changed.
`Kind::parse`, `json_state`, and `state_value` are `pub(crate)`.
`RawState` and its fields are `pub(crate)`.

A list body whose account does not match the key is not a token.
A contact body whose account does not match the key is not a token.
The inbox name stays Inbox.
The email token stays `s1`, not `evil`.

## Proof

The directory is `crates/peekbox-store`.
The rustc is 1.98.1.
`RUSTC` is `/Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc`.
`CARGO_TARGET_DIR` is `/Users/stef/.cache/cargo-target`.

Before the edit, `rustcheck --clippy .` passed.
The output was `PASS  fmt ok · clippy ok · test ok (.)`.
After the edit, the same command passed.
The output was the same line.

`cargo clippy --all-targets -- -D warnings -D clippy::pedantic` passed after the edit.

This branch is not pushed.

```
crates/peekbox-store/src/catalog.rs
L0 check_kind_state
L1   Manifest::check_shape core
L0 parse_kind
L1   Kind::parse core
L0 canon_list
L1   state_value core
L0 canon_contact
L1   state_value core
```
