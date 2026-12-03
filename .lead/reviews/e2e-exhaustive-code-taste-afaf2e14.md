GO aeff9a9a783b1e70eefdc2a97aeeec090a541324

The six repairs are in the code. No new leak. The four accepted items stay ok.

Accepted, not marked leak: `serve.rs` `off_runtime` is the bare thread. Catalog walk helpers stay on the list node. `commit.rs` `newest_snapshot` stays on `Gen`. `command.rs` `with_exists` keeps the EXPUNGE load and the body load. The manifest list is cached.

## Grade

| file | isolate | perf | read | note |
| --- | --- | --- | --- | --- |
| docs/STORAGE.md | ok | ok | ok | The list sentence matches the cache. A hit does not LIST. The window is `idle_poll`. The default is 30 seconds. |
| crates/peekbox-store/src/test_state.rs | gold | ok | gold | One hello `entry`. View, cache, merge, and commit tests call it. |
| crates/peekbox-store/src/view.rs | ok | ok | ok | `mark_confirmed` stores each parent once. `Loaded` borrows the manifest. |
| crates/peekbox-store/src/catalog.rs | ok | ok | ok | List and contact loaders call one `mark_confirmed`. It stores each parent once. |
| crates/peekbox-store/src/read.rs | ok | ok | ok | `manifest_ids` borrows `jmap_id`. The pin check uses that set. |
| crates/peekbox-imap/src/body.rs | ok | ok | — | `structure` calls `fields` once. The header scan stays dense. |
| crates/peekbox-store/src/cache.rs | ok | ok | ok | The test calls `test_state::entry`. The cache path is unchanged. |
| crates/peekbox-store/src/merge.rs | ok | ok | ok | `prev` calls `test_state::entry`. |
| crates/peekbox-store/src/commit.rs | ok | ok | ok | The planted manifest calls `test_state::entry`. `newest_snapshot` stays on `Gen`. |

No leak.
