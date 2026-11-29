GO d6f5f44a3db34b6d8dc29b165bb346f67e897ea5 21

Spine: list the chain, keep complete bodies, commit or present, resume one token.
Hot: `Manifest::parse`, `assign_uids`, `fnv1a`, `head_then_put`. Do not split those.
No leak. No fail. `path_id("a/b")` and `x612f62` share a key. That is the contract.

| file | isolate | perf | read | note |
| --- | --- | --- | --- | --- |
| Cargo.lock | gold | gold | gold | generated lockfile, not a spine |
| Cargo.toml | gold | gold | gold | pinned manifest |
| src/bucket.rs | gold | gold | gold | backend verbs; put resolves a lost response |
| src/catalog.rs | gold | ok | ok | one parse per list or contact body; the list confirm clones the doc; `check_kind_state` builds a dummy manifest so `check_shape` stays the state rule |
| src/commit.rs | gold | ok | gold | `classify` parses each body once and `read_kept` does not parse; `stamp` copies the data manifest into the confirm; a later prune loads the bucket again |
| src/error.rs | gold | gold | gold | one kind and a string |
| src/key.rs | ok | ok | gold | `under_prefix` has no caller; `hash16` keeps 16 chars of a full hex; the token collision is the contract |
| src/lib.rs | gold | gold | gold | a reader uses `ReadStore`; a writer uses `CommitStore` |
| src/manifest.rs | gold | gold | gold | one parse checks the shape; the canonical map is the stored body |
| src/memory.rs | ok | ok | gold | the list filter is a local `under`, same shape as s3; `load_manifest` copies `Bytes` out to the read API |
| src/merge.rs | gold | ok | gold | the next manifest owns its entries; `prev` stays borrowed |
| src/policy.rs | gold | gold | gold | one limit record and one gate |
| src/prune.rs | gold | ok | ok | the result owns the selected keys; `Result` never fails so callers can use `?` |
| src/read.rs | gold | gold | gold | one parse per stored body, then `read_kept` |
| src/resume.rs | gold | gold | gold | borrows rows; clones only the winning `JmapState` |
| src/s3.rs | ok | ok | gold | local `under` matches memory; `load_manifest` copies `Bytes` out; `head_then_put` is the one blob byte check |
| src/seqmap.rs | gold | gold | gold | index and binary search |
| src/store.rs | gold | gold | gold | read and commit traits stay split |
| src/test_state.rs | gold | gold | gold | one shared token stub |
| src/uid.rs | gold | gold | gold | one hash path; the retry buffer is the input, not a second copy |
| src/view.rs | gold | ok | gold | `read_kept` does not parse; the tip clone is the merge base; the first entry clone is the view |

Leaks: none.

```
src/read.rs
L0 mailbox
L1   load_stable
L2     load_once core
L1   parse_bodies core
L1   blob_sizes core
L1   read_kept
L2     finish
L3       walk core
L3       assign_uids core
```

```
src/commit.rs
L0 mailbox
L1   classify
L2     Manifest::parse core
L1   read_kept
L2     finish core
L1   stage_blobs
L2     head_then_put core
L1   merge core
L1   put_manifest core
L1   stamp core
L1   prune_after_confirm
L2     prune core
```

```
src/resume.rs
L0 sync_state
L1   one_tree core
```

```
src/catalog.rs
L0 commit_mailbox_list
L1   load_lists
L2     parse_list core
L1   project
L2     view::walk core
L1   merge_rows core
L1   put_list core
L0 commit_contacts
L1   load_contacts
L2     parse_contact core
L1   store_contact_blob
L2     head_then_put core
L1   merge_contacts core
L1   put_contact core
```

```
src/memory.rs
L0 sync_state
L1   mail_rows
L2     Manifest::parse core
L1   resume_heads
L2     parse_list core
L2     parse_contact core
L1   sync_state core
```
