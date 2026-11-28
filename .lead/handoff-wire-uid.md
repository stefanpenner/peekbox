# wire-uid handoff

Branch: wire-uid
Base: a2032f1f14026af8de4a07ac8217b51b87ca2b79
Code tip: 1f7c80132ae1b8b314a03e20bb86d39acdd8be0b
This note is the next commit. It does not change the code.

The oldest manifest key that contains a jmap id claims the wire uid.
A later key does not change that uid.
UIDVALIDITY stays 1.
The stored merge uid is not the wire uid.
The fix does not change flags.

Test in crates/peekbox-store/src/view.rs:

- view::tests::a_later_key_keeps_the_older_id_wire_uid

Id c91ff961dafb8451 keeps uid 4033028291.
A later key adds id c3e6ad9eba522318.
The new id gets a different uid.
Before the fix, the older id uid became 2936836857.
After the fix, the older id uid stays 4033028291.

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-store.

- rustcheck crates/peekbox-store --clippy passed. fmt, clippy, and the crate tests were ok.
- cargo clippy --manifest-path crates/peekbox-store/Cargo.toml --all-targets -- -W clippy::pedantic passed.

The new test passed. The other peekbox-store tests passed.
