# warm-cache handoff

Branch: warm-cache-e2e
Base: 704691ae9e4c352a991e2eb1d57b5fc4f039fd04
Repair: 2be504365933ad371a9cd36a61a61b3ea3febb32
Tip: 2be504365933ad371a9cd36a61a61b3ea3febb32
This note is the next commit. Its parent is the tip.

A second read of the same mailbox does not call LIST, GET, or HEAD.
The first read may call each of those once.
SharedStore keeps the cache. A clone uses the same cache.

Two lists in one open window keep every key.
The caller receives the merged list.
A later older list does not erase a newer key.

After the window, a list that started earlier keeps a newer key.
That list does not move the window.
A list that starts later replaces the rows.
A key that list omits stays omitted.
The open window still keeps a key a later list omits.

The list window is settings.idle_poll.
main passes that duration into SharedStore.
The default poll is 30 seconds.
A window of 1 second sees a new key after the clock advances 1 second.
Tests advance a clock. They do not sleep.
After the window, the next read calls LIST once.
That read calls GET only for a new manifest key.
That read calls HEAD only for a blob with no stored size.
The cache does not keep a missing blob. The next read calls HEAD again.
The cache does not keep a short manifest body. The next read calls GET again.
The cache returns conflict when the same key has a different body.
The detail is "manifest body differs". The cache does not replace the kept body.
The cache returns conflict when a verified blob size changes.
The detail is "blob head mismatch".
The cache does not keep an admin object.
A pin that names a missing id still returns shrunk.
A fork stays visible.
A cached view matches a MemoryStore read with no cache.
UIDNEXT stays the value on the visible manifest.
Help text is unchanged.

The late-list test failed first.
The returned keys were ["old"]. The expected keys were ["new", "old"].

Tests in crates/peekbox-store/src/cache.rs:

- cache::tests::a_late_older_list_keeps_a_newer_key_after_the_window
- cache::tests::a_later_list_after_the_window_drops_a_deleted_key
- cache::tests::a_list_between_two_starts_keeps_the_newer_key_after_the_window
- cache::tests::an_open_window_keeps_a_key_a_later_list_omits
- cache::tests::a_slow_list_uses_the_start_time_from_before_the_list
- cache::tests::a_newer_list_stays_when_an_older_list_was_stored_first
- cache::tests::a_later_older_list_does_not_erase_a_newer_key
- cache::tests::a_one_second_window_sees_a_new_key
- cache::tests::a_second_read_of_the_same_mailbox_does_not_list_get_or_head
- cache::tests::a_poll_lists_once_and_skips_loaded_keys
- cache::tests::a_new_key_after_the_poll_is_loaded_and_a_new_blob_is_headed_once
- cache::tests::a_missing_blob_is_headed_again
- cache::tests::a_short_manifest_body_is_read_again
- cache::tests::a_changed_manifest_body_stays_the_cached_body
- cache::tests::a_different_body_for_the_same_key_is_a_conflict
- cache::tests::a_different_blob_size_is_a_conflict_and_a_miss_is_not_kept
- cache::tests::an_admin_body_is_not_cached
- cache::tests::a_second_mailbox_is_still_listed
- cache::tests::a_missing_manifest_get_still_lists_again
- cache::tests::a_pin_still_rejects_a_missing_id
- cache::tests::a_fork_stays_visible

Test in crates/peekbox/src/store.rs:

- tests::a_shared_store_keeps_the_cache_across_reads

Files:

- crates/peekbox-store/src/cache.rs

Taste grade: gold

| file | isolate | perf | read | note |
| --- | --- | --- | --- | --- |
| crates/peekbox-store/src/cache.rs | gold | gold | gold | note_list keeps a newer key |

```
crates/peekbox-store/src/cache.rs
L0 list_manifest_meta
L1   known_list
L1   keep_list
L2     note_list core
L0 load_manifest
L1   known_body core
L0 head_blob
L1   known_size core
```

rustcheck --clippy passed for crates/peekbox-store.
rustcheck --clippy passed for crates/peekbox.
Toolchain: rustc 1.98.1. CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
