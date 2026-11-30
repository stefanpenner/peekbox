# Pure functions v1

Version: 1. Date: 2026-11-27.

`peekbox_store::view::visible_view` builds the mailbox view. The IMAP wire uid is the stored uid on the entry. `UIDNEXT` and `UIDVALIDITY` come from the visible manifest.

## Sync state

Function: `peekbox_store::resume::sync_state`.

The input is the manifests for one account. That set includes confirms, snapshots, and deltas. The candidates are still the complete confirms and the snapshots that have a child. The rule is in `docs/STORAGE.md` under "Sync state".

- An empty input returns none.
- One `confirm` and one later `snapshot` that share a `parent` are one chain. The result is the highest token.
- A second `confirm` on that `parent` returns a fork. A second `snapshot` that has a child returns a fork. A `delta` that has a child on that `parent` returns a fork.
- A fork is not a token.
- Otherwise it returns the `jmap_state` of the highest `seq`, then the lowest key.
- A returned confirm has its parent in the input. The parent `seq` is strictly less than the confirm `seq`.

Vector `spec/vectors/resume.json`:

- Confirm seq 2, parent 1, key `b`, tokens `Email` `s2`, `Mailbox` `m1`, `ContactCard` `c1`, `AddressBook` `a1`. Parent seq 1 is present.
- Snapshot seq 4, parent 2, key `d`, tokens `Email` `s4`, and the other three tokens `m1`, `c1`, `a1`. It has a child.
- The result tokens have `Email` `s4`.
- A second confirm seq 3, parent 1, key `c` makes a fork. The result is a fork.
- Input with only a delta returns none.

Lean proves that a returned confirm has `parent_seq < seq`, and that a fork is not turned into a token.

## Prune selector

Function: `peekbox_store::prune::select_prune`.

Input records have `key`, `seq`, and `written_unix`. The other inputs are `retained_seq`, `now_unix`, and `retention_secs`.

A key is selected only when all three are true:

- `seq` is strictly less than `retained_seq`.
- `now_unix - written_unix` is strictly greater than `retention_secs`.
- Every `jmap_id` on the record is also on the retained snapshot.

The result never contains the retained snapshot. The result never contains a record with `seq` greater than or equal to `retained_seq`. The result never contains a record that holds a `jmap_id` the snapshot lacks.

The IMAP wire uid is the stored uid. A flag change keeps that uid. `UIDNEXT` on the visible manifest is greater than every uid in the mailbox. Lean proves that the served uid equals the stored uid.

Vector `spec/vectors/prune.json`. `retained_seq` is 10. `retention_secs` is 100. `now_unix` is 1000.

- seq 9 at unix 800 is selected. The age is 200.
- seq 9 at unix 950 is not selected. The age is 50.
- seq 10 at unix 100 is not selected. It is the retained snapshot.
- seq 11 at unix 100 is not selected. It is newer.
- seq 1 at unix 0 is selected when its `jmap_id` set is inside the snapshot.
- seq 1 at unix 0 is not selected when it holds a `jmap_id` the snapshot lacks.

Lean proves that every selected `seq` is strictly less than `retained_seq`. The theorem names `peekbox_store::prune::select_prune`.

These functions are pure. Lean proves them. Rust tests load the same vectors in `spec/vectors/`. Names below are the Rust names.

A range bound is a number or star. A range is a pair of bounds. Numbers are `u32`. The number 0 is a parse error. A number above `u32::MAX` is a parse error.

## Sequence and UID map

Functions: `peekbox_store::seqmap::uid_of` and `peekbox_store::seqmap::seq_of`.

Input `uids` is sorted and unique. Sequence numbers start at 1.

- `uid_of(uids, seq)` is `uids[seq - 1]` when `seq` is in `1..=uids.len()`. Else it is none.
- `seq_of(uids, uid)` is the 1-based index of `uid`. Else it is none.

On one snapshot this map is a bijection between `1..=len` and the uid set.

Vector `spec/vectors/bijection.json`: uids `[1, 5, 9]`.

- seq 1 gives uid 1. seq 2 gives uid 5. seq 3 gives uid 9.
- seq 0 and seq 4 give none.
- uid 5 gives seq 2. uid 2 gives none.

## Sequence-set parse

Functions:

- `peekbox_imap::seqset::parse_set` parses one grammar for sequence sets and UID sets.
- `peekbox_imap::seqset::resolve_sequence(ranges, count)` returns sequence numbers.
- `peekbox_imap::seqset::resolve_uids(ranges, uids)` returns uids that exist.

Grammar: one or more items, separated by one comma. An item is a bound or `bound:bound`. A bound is `*` or a decimal integer with no leading zero, except the integer is not 0. An empty string, a trailing comma, `1:`, and `1,,2` are errors.

`resolve_sequence`:

- `count` is `N`.
- When `N` is 0, the result is empty. Star does not invent a message.
- Star means `N` when `N >= 1`.
- A range with the left number greater than the right number is swapped.
- Numbers greater than `N` are left out. Numbers that remain are sorted and unique.

`resolve_uids`:

- `uids` is sorted and unique.
- When `uids` is empty, the result is empty.
- Star means the last uid when the list is non-empty.
- A number that is not in `uids` is left out.
- The result is sorted and unique.

Vector `spec/vectors/seqset.json`, with count 3 and uids `[10, 20, 30]`:

- `1,3` resolves to sequences 1 and 3, then uids 10 and 30.
- `3:1` resolves to sequences 1, 2, and 3.
- `*` resolves to sequence 3 and uid 30.
- `2:*` resolves to sequences 2 and 3.
- Count 0 and text `*` resolves to no sequences.
- UID text `30:10` resolves to uids 10, 20, and 30.
- UID text `15` resolves to no uids.
- Empty uid list and text `*` resolves to no uids.
- `0`, `1:`, and `` are parse errors.

## Partial slice

Function: `peekbox_imap::section::slice_partial(body, start, count) -> body slice`.

`start` is a byte offset. `count` absent means through the end. The result is always a subslice of `body`. The function does not panic.

- When `start >= body.len()`, the result is empty.
- When `start + count` passes the end, the result stops at the end.
- `count` 0 gives an empty slice.

Vector `spec/vectors/slice.json`, body `abcdef`:

- start 2 and count 2 gives `cd`.
- start 2 and count absent gives `cdef`.
- start 5 and count 10 gives `f`.
- start 6 and count 1 gives empty.
- start 0 and count absent gives `abcdef`.

## Manifest merge

Function: `peekbox_store::merge::merge(prev, incoming) -> Manifest`.

`prev` is a valid manifest. Apply `incoming` in order.

- The same `jmap_id` keeps its uid, its blob, and its size.
- The same `jmap_id` takes the new flags and the new internaldate.
- A new `jmap_id` gets uid `uidnext`, then `uidnext` grows by 1.
- `uidvalidity` does not change.
- No entry is removed.
- A bad flag, a bad internaldate, an empty `jmap_id`, or a blob that is not 64 lowercase hex characters is an error.
- A different blob on an existing `jmap_id` does not change the stored blob.

Vector `spec/vectors/merge.json`:

- Blob H is SHA-256 of `hello`: `2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824`. Size 5.
- Blob W is SHA-256 of `world`: `486ea46224d1bb4fb680f34f7c9ad96a8f24ec88be73ea8e5a6c65260e9cb8a7`. Size 5.
- Prev has uidvalidity 1, uidnext 2, and one entry. That entry has uid 1, blob H, flags `["\\Seen"]`, internaldate `2026-11-27T00:00:00Z`, size 5, jmap id `A`.
- Incoming has id `A` with blob W, flags `["\\Flagged"]`, internaldate `2026-11-27T01:00:00Z`, size 5.
- Incoming also has id `B` with blob W, flags `[]`, internaldate `2026-11-27T02:00:00Z`, size 5.
- Result keeps uid 1 and blob H for id `A`. Flags become `["\\Flagged"]`. Date becomes `2026-11-27T01:00:00Z`.
- Id `B` has uid 2 and blob W.
- `uidnext` is 3. `uidvalidity` is 1.

## Write reject

Function: `peekbox_imap::reject::is_write(command) -> bool`.

Trim ASCII space. Compare the first atom with ASCII case fold. When the first atom is `UID`, include the second atom.

These atoms are writes: `APPEND`, `STORE`, `COPY`, `MOVE`, `EXPUNGE`, `CREATE`, `DELETE`, `RENAME`, `SUBSCRIBE`, `UNSUBSCRIBE`, `REPLACE`.

`UID` plus one of those atoms is a write. `UID FETCH` and `UID SEARCH` are not writes. `FETCH`, `SEARCH`, `SELECT`, and `EXAMINE` are not writes. Any other command is not a write.

Vector `spec/vectors/reject.json`:

- `APPEND`, `store`, `UID STORE`, `UID EXPUNGE`, `Move` are true.
- `FETCH`, `UID FETCH`, `UID SEARCH`, `SELECT`, `EXAMINE`, `NOOP` are false.
