# Auth slash handoff

Branch: auth-slash
Tip: 207832ae30887aeb367c21d2a9c790e8ddbec0c3
Base: 0dbe2cb26bcdf603f0bd6cd88e43f047487661e7

The config parse rejects an account id that contains `/`.
Account `ab` still parses.
Account `a/b` does not parse.
The wire name is still the account, a slash, and the mailbox.

Test: config::tests::rejects_account_id_with_slash
File: crates/peekbox-auth/src/config.rs

Work directory: crates/peekbox-auth
Set CARGO_TARGET_DIR to /Users/stef/.cache/cargo-target.
Use Rust 1.98.1 from rustup. Do not use the Cargo on PATH.

Command: rustcheck --clippy
Result: PASS. fmt is ok. clippy is ok. The tests are ok.

Command: rustup run 1.98 cargo clippy --all-targets -- -D warnings -W clippy::pedantic
Result: clean.

The old auth tests passed with the new test.
This fix is not pushed.
