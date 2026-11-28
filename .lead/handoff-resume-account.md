# resume-account handoff

Branch: resume-account
Base: a2032f1f14026af8de4a07ac8217b51b87ca2b79
Code tip: a1458922b54a8576a77ca5d5a2db730a90a2cc77
This note is the next commit. It does not change the code.

mail_rows rejects a confirm when the key account or the body account is not the requested account.
That confirm does not become a resume token.
The reader skips that confirm. Fork stays false.
The wire uid is unchanged. Prune is unchanged.

Test:

- memory::tests::a_confirm_under_good_with_body_account_evil_is_not_a_token

The confirm key is under account good. The body account is evil. The body token is evil.
Before the fix, sync_state returned token evil.
After the fix, sync_state returns token s1. The mailbox fork is false.

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-store.

- rustcheck crates/peekbox-store --clippy passed. fmt, clippy, and the crate tests were ok.
- cargo clippy --manifest-path crates/peekbox-store/Cargo.toml --all-targets -- -D warnings -W clippy::pedantic passed.

The new test passed. The other peekbox-store tests passed.
