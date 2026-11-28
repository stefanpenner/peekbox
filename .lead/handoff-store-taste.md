# store-taste handoff

Branch: store-taste
Base: 5c323decacc71aedbe4968de146ab6a37b4bd894
Code tip: f7d0767d010d0fccb9ab303904f896776bd85f76
This note is the next commit. It does not change the code.

Behavior is the same.
The store tests passed.
Do not land this branch.
Do not push this branch.

## Deleted copies

- catalog.rs:544. Deleted the child scan loop in walk_chain. It calls view::walk.
- catalog.rs:283. Deleted the head match and the put in store_contact_blob. It calls commit::head_then_put. The head read stays. The call to bucket.put stays.
- catalog.rs:802. Deleted the kind and state match in check_list. Deleted the same match in check_contact at line 832. Both call check_kind_state.
- commit.rs:399. Deleted the second body copy in classify. reader_keeps reads the body stored on RawManifest.
- merge.rs:69. Deleted prev.clone(). That clone copied entries and the update dropped them. The result still copies account, mailbox, and jmap_state. The result keeps those fields. entries is the list from line 28.
- view.rs:356. Deleted loaded.to_vec() in assign_uids. That clone copied every manifest so the code could sort by key. The sort uses indexes. The first entry clone stays. The view keeps that entry. The tip manifest is copied once into the chain result. The result keeps that manifest.

The mail kind gate in manifest.rs:222 is unchanged.
That file is outside this edit.

A linear snapshot chain does not set fork.
A real fork still sets fork.

Wire uid order is first-seen.
The oldest manifest key is first.
The code does not sort jmap ids.
Id c91ff961dafb8451 keeps uid 4033028291.
A later key adds c3e6ad9eba522318.

A confirm whose account does not match the key is not a token.
path_id is unchanged.
path_id("a/b") stays x612f62.

A lost manifest put still succeeds only after a read of the same body.
That read is in commit::put_new.
This edit does not delete it.
A lost blob put still returns the put error.
The next head of that key succeeds when the size matches.

## Proof

Toolchain: rustc 1.98.1.
CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-store.

- rustcheck --clippy crates/peekbox-store passed. fmt, clippy, and the crate tests were ok.
- cargo clippy --manifest-path crates/peekbox-store/Cargo.toml --all-targets -- -D warnings -D clippy::pedantic passed.
- view::tests::a_later_key_keeps_the_older_id_wire_uid passed.
- memory::tests::a_confirm_under_good_with_body_account_evil_is_not_a_token passed.

Before the edit, those two tests passed.
After the edit, those two tests passed.
