# Storage contract v1

Version: 1. Date: 2026-11-27. Owner: peekbox.

Change 2026-11-29: a list row has `parent`, a list has no `uidnext`, and a contact has no `uidnext` and no `uidvalidity`.

This file is the Garage layout for mail. The pull tool `jhoard` writes it. The peekbox server reads it. The same rules are in `~/src/jhoard/.lead/GARAGE-CONTRACT.md`.

Addendum 1 says Garage has no conditional writes. This file follows that fact. Source: `https://garagehq.deuxfleurs.fr/documentation/reference-manual/known-issues/`.

jhoard addendum 2 says a reader picks the highest manifest number and does not use a pointer. This file uses a pointer as a hint only. The reader LISTs manifest keys and applies `visible_view`. Peekbox owns this spec.

## Words

A blob is the raw RFC 5322 bytes of one message. The bytes have no added header and no compression.

A blob key is the SHA-256 of those bytes. The hex form is 64 lowercase hex characters.

A generation is the manifest sequence number. The first data manifest uses sequence 1. The decimal form has no leading zero. The key form is 20 digits with leading zeros.

The prefix has no leading slash and no trailing slash. An empty prefix means the key starts at the bucket root. A non-empty prefix is followed by one slash.

An account token and a mailbox token match `^[A-Za-z0-9_-]{1,128}$`. Any other id is stored as `x` plus the lowercase hex of its UTF-8 bytes. The Rust function is `peekbox_store::key::path_id`.

A manifest is complete when every blob it names exists and the stored size equals the object size.

A manifest is confirmed when another complete manifest has `parent` equal to its `seq`.

## Keys

```text
{prefix}/blobs/sha256/{hh}/{hex}
{prefix}/manifests/{account}/{mailbox}/{seq20}-{hash16}.json
{prefix}/pointers/{account}/{mailbox}
{prefix}/mailboxes/{account}/snapshots/{seq20}-{hash16}.json
{prefix}/mailboxes/{account}/pointer
{prefix}/contacts/{account}/blobs/sha256/{hh}/{hex}
{prefix}/contacts/{account}/snapshots/{seq20}-{hash16}.json
{prefix}/contacts/{account}/pointer
```

`{hh}` is the first two characters of the blob hex. `{hash16}` is the first 16 lowercase hex characters of the SHA-256 of the canonical manifest bytes. The key names the body. A second body would have a different key. The writer does not replace a manifest body.

`{seq20}` is the sequence number as 20 digits. LIST order is sequence order, then hash order.

## S3 use

The API is S3 only. There is no K2V. Use path-style URLs. The region string is `garage`. The endpoint comes from config.

Garage does not support conditional PUT. `If-Match` and `If-None-Match` on PUT are not a lock. The writer does not send them for mutual exclusion. Garage ignores those headers and returns no error.

One PUT stores a whole object or it does not store that object. A later GET returns the whole old body, the whole new body, or a not-found.

The writer sends HEAD, GET, PUT, and LIST. The writer also sends DELETE for one case. That case is in "Compact and prune". The writer never sends DELETE for a blob key.

The reader sends only HEAD, GET, and LIST. The server never sends PUT or DELETE.

## One writer

One pull process writes one account. The process holds an exclusive `flock` on `{state_dir}/peekbox-{account}.lock` for the whole commit. The lock is on the pull host. It is not a Garage object.

The reader stays safe when two writers run by accident. Safety means the rules in the Read section. The fork metric fires. A later single writer can merge the fork by a normal commit.

## Pointer

The pointer is a hint. The last PUT wins. The reader does not use it to choose the snapshot.

```json
{"v":1,"key":"manifests/acct/box/00000000000000000002-0123456789abcdef.json","seq":2,"uidvalidity":1}
```

`key` is under the prefix and has no leading slash.

## Manifest

Canonical JSON has sorted object keys, no extra space, and UTF-8. Unknown fields are an error. `uidvalidity` is always 1.

```json
{
  "v": 1,
  "seq": 1,
  "parent": 0,
  "kind": "snapshot",
  "account": "acct",
  "mailbox": "box",
  "uidvalidity": 1,
  "uidnext": 2,
  "jmap_state": {
    "Email": "s1",
    "Mailbox": "m1",
    "ContactCard": "c1",
    "AddressBook": "a1"
  },
  "entries": [
    {
      "uid": 1,
      "blob": "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
      "flags": ["\\Seen"],
      "internaldate": "2026-11-27T00:00:00Z",
      "size": 5,
      "jmap_id": "A"
    }
  ]
}
```

Rules for a valid manifest:

- `kind` is `delta`, `snapshot`, or `confirm`.
- A `delta` manifest has no `jmap_state` field.
- A `snapshot` manifest and a `confirm` manifest have `jmap_state`.
- `jmap_state` has the keys `Email`, `Mailbox`, `ContactCard`, and `AddressBook`.
- Each token is a string of 1 to 256 bytes. It has no NUL and no ASCII control byte.
- `seq` is greater than or equal to 1. `parent` is greater than or equal to 0. A root manifest has `parent` 0 and `seq` 1.
- `account` and `mailbox` match the key.
- `entries` is sorted by `uid`. Each `uid` appears once. Each `uid` is in `1..uidnext`.
- `blob` is 64 lowercase hex characters. `size` equals the blob length.
- `jmap_id` is unique in the manifest. It is 1 to 200 UTF-8 bytes and it has no NUL.
- `internaldate` matches `^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$`.
- `flags` is sorted by raw byte order. Each flag is unique.
- A flag matches `^(\\[A-Za-z][A-Za-z0-9]{0,30}|[!#$&'+-\[^-z|}-~]{1,64})$`.
- `\Recent` is an error.

Entry rules for a child that extends its parent are in `docs/PURE.md`.

## Mailbox list and contacts

The mailbox list uses the same sequence, parent, confirm, and pointer-hint rules.

A list object has the keys `v`, `seq`, `parent`, `kind`, `account`, `uidvalidity`, `rows`, and optional `jmap_state`. It has no `uidnext`. A list that contains `uidnext` is an error. An unknown key is an error.

A list row has the keys `id`, `name`, `role`, and `parent`. `parent` is a mailbox id or null. A row with no `parent` key is an error. `role` is `inbox`, `archive`, `drafts`, `sent`, `junk`, `trash`, or null. Any other role is an error. At most one inbox. A name has no `/`, no ASCII control byte, no `*`, and no `%`. Rows are sorted by `id`. A child list contains every parent id.

A contact object has the keys `v`, `seq`, `parent`, `kind`, `account`, `entries`, and optional `jmap_state`. It has no `uidnext` and no `uidvalidity`. Either key is an error. An unknown key is an error. Each entry is `{"id","vcf","json"}` with blob hashes. The store reads contact snapshots when it loads a mailbox list. The store also reads them when it resumes. IMAP commands do not serve contacts.

When the server loads a mailbox list, a document that fails to parse adds one to `peekbox_store_rejected_docs_total`. The labels are `kind` and `reason`. A rejected list uses kind `list`. A rejected contact uses kind `contact`. The server logs one warning. The warning has the key. The warning does not have the body.

## Commit

The writer uses this order.

1. Take the account `flock`.
2. LIST the manifest prefix. Build the previous view with `visible_view`. A missing list means an empty mailbox. `uidvalidity` is 1. `uidnext` is 1.
3. PUT each new blob that HEAD does not show. A HEAD result with the same size is not enough. GET the body. The same bytes skip the PUT. Different bytes are a conflict. The stored body stays. A different size is still an error. HEAD the blob again before the manifest PUT.
4. Build the data manifest with `peekbox_store::merge::merge`. Set `parent` to the previous visible sequence, or 0. Set `seq` to one more than the highest sequence in the LIST, or 1.
5. PUT the data manifest at its hash key. GET it and compare the bytes.
6. PUT a confirm manifest. It has the same entries, the same `uidnext`, the same `uidvalidity`, and the batch `jmap_state`. Its `parent` is the data `seq`. Its `seq` is the data `seq` plus 1. GET it and compare the bytes. This PUT is the commit of the entries and of the sync state together.
7. PUT the pointer hint at the confirm key. A lost pointer response does not fail the commit.
8. Release the `flock`. Return ack only after step 6 compares equal.

The data manifest `kind` is `snapshot` when a compact is due. Otherwise the kind is `delta`. The confirm manifest `kind` is `confirm`. A compact is due when the count of commits since the last snapshot is greater than or equal to `compact_every_commits`, or the age of that snapshot is greater than or equal to `compact_every_secs`. The defaults are 100 commits and 86400 seconds. The first commit is a snapshot.

A crash before step 6 can leave a data manifest that is not confirmed. It is not visible. The sync state does not advance. The next commit LISTs it and picks a higher sequence. Do not delete the orphan.

There is no `state/{account}/pull.json` in the bucket and no mutable pull file on the host. The `flock` file holds no tokens. The writer must not PUT or DELETE that key.

## Sync state

The JMAP tokens for one batch live on the `confirm` manifest that commits that batch. A `snapshot` carries the same four tokens. A `delta` does not.

The resume function is `peekbox_store::resume::sync_state`. It reads manifests for the account. That includes mailbox manifests and contact manifests.

1. A candidate is a complete `confirm` whose parent manifest is complete, or a complete `snapshot` that has a child.
2. When the candidate set is empty, the result is none. The writer does a full pass.
3. A `snapshot` with no child is not a fork. A `delta` with no child is not a fork.
4. One `confirm` and one later `snapshot` that has a child may share a `parent`. That pair is one chain. It is not a fork. Resume returns the `jmap_state` on the candidate with the highest `seq`, then the lowest key.
5. A `delta` that has a child on that chain `parent` is a fork. A second `snapshot` that has a child and shares that `parent` is a fork. A second `confirm` that shares that `parent` is a fork.
6. On a fork, the writer stops. The writer does not pick one token. The writer does not overwrite the other manifest. The fork metric fires.
7. Otherwise the result is the `jmap_state` on the candidate with the highest `seq`, then the lowest key.

The state cannot move ahead of durable data. The tokens are inside the confirm object. That object is one PUT. Resume does not read a token from a `delta`. Resume does not read a token from a `confirm` whose parent is missing or incomplete.

A second writer does not replace a confirm key. The second writer creates another key. The two keys share a parent. That is a fork. It is not a silent overwrite.

The IMAP server ignores `jmap_state`. It still accepts the field when it parses a manifest.

A lost PUT response is resolved with HEAD or GET. A lost blob PUT succeeds only when GET returns the same bytes. The same size with different bytes is a conflict. Do not send a different body to an existing manifest key.

## Read

The function is `peekbox_store::view::visible_view`.

1. LIST the manifest keys for the mailbox.
2. Load each object. Skip a manifest that is not valid JSON or that fails validation.
3. Skip a manifest that is not complete. The reader never emits an entry from an incomplete manifest.
4. A manifest with no child in the complete set is not confirmed. The reader does not use it as the visible tip.
5. The visible `jmap_id` set is the entries on the chain tip. The tip may be a delta, a snapshot, or a confirm. An id the tip omits leaves the folder. An ancestor snapshot does not put that id back. A later delta may omit an id. A later manifest may add an id. A fork keeps an id that a confirmed sibling holds. That omission is not a fork. Blobs stay.
6. When several confirmed children share a parent, record a fork and follow the lowest key for the flags of a shared `jmap_id`.
7. The IMAP wire uid of a `jmap_id` is the stored `uid` on the oldest key that holds that id. A later manifest does not change that uid. A flag change keeps that uid.
8. `UIDNEXT` is the `uidnext` on the visible manifest. `UIDNEXT` is greater than every uid in the view. A uid greater than or equal to `UIDNEXT` is invalid. The view does not use one past the highest uid.
9. One `confirm` and one later `snapshot` may share a `parent`. That pair is one chain. The view fork stays false. A `snapshot` with no child is not a fork. A `delta` with no child is not a fork. A `delta` that has a child on that chain `parent` is a fork. A second `snapshot` that has a child and shares that `parent` is a fork. A second `confirm` that shares that `parent` is a fork. A confirmed manifest that is not an ancestor of the newest snapshot and is not on the walk is a fork.
10. The IMAP snapshot is this view. Sequence numbers follow the wire uid order. `UIDVALIDITY` is the `uidvalidity` on the visible manifest.

The subset property: take a set of confirmed manifests `S`. Add manifests whose keys are all greater than every key in `S`. An id that the chain tip omits leaves the folder. A remaining id keeps its uid.

A new key that sorts before a key the reader already has is outside that property. TLA config `Reorder` checks it. A counterexample is a finding. Do not drop the invariant.

The pointer may prefetch one GET. The choice still comes from the LIST.

When a manifest GET returns not-found, LIST again. Start again at the newest confirmed snapshot. Do not emit a view from a partial walk. When the read does not cover the pin, return a store error. Keep the pin. A snapshot that omits an id is not that error.

## Removal

The chain tip is the id set. The tip may be a delta, a snapshot, or a confirm. An id the tip omits leaves the folder. An ancestor snapshot does not put that id back. A later delta may omit an id. A later manifest may add an id. A fork keeps an id that a confirmed sibling holds. A prune does not change the view. Blobs stay.

## Compact and prune

A snapshot manifest has `kind` `snapshot` and the full entry list of the view at compact time. Its `parent` is the previous tip sequence.

The writer prunes after a compact, and also when `prune_interval_secs` has elapsed. The default is 86400 seconds.

`retention_secs` defaults to 604800. That is 7 days. `max_pin_secs` defaults to 86400. That is 1 day. `retention_secs` must be greater than `max_pin_secs`. The server ends IDLE and the session when the pin age reaches `max_pin_secs`. A pin is shorter than the retention window. A prune cannot remove a manifest that a live pin still needs.

The selector is `peekbox_store::prune::select_prune`. The input is a list of manifest records `{key, seq, written_unix, jmap_ids}`, plus `retained_seq`, the retained snapshot `jmap_id` set, `now_unix`, and `retention_secs`. `retained_seq` is the sequence of the newest confirmed snapshot. A key is selected only when all three are true. `seq` is strictly less than `retained_seq`. `now_unix - written_unix` is strictly greater than `retention_secs`. Every `jmap_id` on that manifest is also on the retained snapshot. The selector does not return the retained snapshot. It does not return a newer key. It does not return a manifest that holds a message the snapshot lacks. The writer DELETEs only those manifest keys. The writer never DELETEs a blob, a pointer, an admin object, a mailbox-list object, or a contact object.

After a prune the writer PUTs `{prefix}/admin/{account}/{mailbox}/prune.json`. The body is `{"v":1,"last_prune_unix":0,"pruned_total":0}`. The writer may replace this object. This is not a DELETE.

A prune does not change the view. The chain tip is the id set. A later delta may omit an id. A later manifest may add an id. Blobs remain.

Alert when the manifest count is greater than `manifest_count_alert`. The default is 10000.

```text
peekbox_manifest_count{account,mailbox} > 10000
```

Alert when the last prune is older than two prune intervals.

```text
time() - peekbox_manifest_last_prune_timestamp_seconds{account,mailbox} > 172800
```

The server reads the count from LIST. The server reads the prune time from the admin object. The server does not prune.

On a fork the server adds one to `peekbox_manifest_fork_total`. Labels are `account` and `mailbox`.

Alert rule:

```text
sum by (account, mailbox) (increase(peekbox_manifest_fork_total[5m])) > 0
```

The alert means two writers committed one mailbox. Run one pull for that account. The next commit merges the fork.

A cache may store a manifest by its key and a blob by its hash. Loss of the cache does not change the view. The list cache returns the stored list until `idle_poll` ends. The default is 30 seconds. A cache hit does not LIST.

## Rust split

`ReadStore` has list manifests, load manifest, head blob, get blob, and load the mailbox list.

`CommitStore` has put blob, commit mailbox, commit mailbox list, commit contacts, and prune manifests. Prune calls `select_prune` and then DELETE. A test shows that a blob key is never deleted. A test shows that the server crate has no delete call.

The server crate uses `ReadStore` only.

## Backend

Tests use an in-memory backend that can fail a PUT, drop a response, hide a key until a flush, and make a lower key visible after a higher key. A second test uses a real S3 endpoint when one is available on this Mac. Record which endpoint.
