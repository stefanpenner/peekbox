# Storage contract v1

Version: 1. Date: 2026-11-27. Owner: peekbox.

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

The writer sends only HEAD, GET, PUT, and LIST. The writer does not send DELETE.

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
  "account": "acct",
  "mailbox": "box",
  "uidvalidity": 1,
  "uidnext": 2,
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

- `seq` is greater than or equal to 1. `parent` is greater than or equal to 0. A root manifest has `parent` 0 and `seq` 1.
- `account` and `mailbox` match the key.
- `entries` is sorted by `uid`. Each `uid` appears once. Each `uid` is in `1..uidnext`.
- `blob` is 64 lowercase hex characters. `size` equals the blob length.
- `jmap_id` is unique in the manifest. It is 1 to 200 UTF-8 bytes and it has no NUL.
- `internaldate` matches `^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$`.
- `flags` is sorted by raw byte order. Each flag is unique.
- A flag matches `^(\\[A-Za-z][A-Za-z0-9]{0,30}|[A-Za-z0-9$][A-Za-z0-9$_.-]{0,30})$`.
- `\Recent` is an error.

Entry rules for a child that extends its parent are in `docs/PURE.md`.

## Mailbox list and contacts

The mailbox list uses the same sequence, parent, confirm, and pointer-hint rules. A list row is `{"id","name","role"}`. `role` is `inbox` or null. At most one inbox. A name has no `/`, no ASCII control byte, no `*`, and no `%`. Rows are sorted by `id`. A child list contains every parent id.

Contacts use the same rules. Each entry is `{"id","vcf","json"}` with blob hashes. The IMAP server does not read the contacts tree.

## Commit

The writer uses this order.

1. Take the account `flock`.
2. LIST the manifest prefix. Build the previous view with `visible_view`. A missing list means an empty mailbox. `uidvalidity` is 1. `uidnext` is 1.
3. PUT each new blob that HEAD does not already show with the same size. A different size is an error. HEAD the blob again before the manifest PUT.
4. Build the data manifest with `peekbox_store::merge::merge`. Set `parent` to the previous visible sequence, or 0. Set `seq` to one more than the highest sequence in the LIST, or 1.
5. PUT the data manifest at its hash key. GET it and compare the bytes.
6. PUT a confirm manifest. It has the same entries, the same `uidnext`, and the same `uidvalidity`. Its `parent` is the data `seq`. Its `seq` is the data `seq` plus 1. GET it and compare the bytes.
7. PUT the pointer hint at the confirm key. A lost pointer response does not fail the commit.
8. Release the `flock`. Return ack only after step 6 compares equal.

A crash before step 6 can leave a data manifest that is not confirmed. It is not visible. The next commit LISTs it and picks a higher sequence. Do not delete the orphan.

A lost PUT response is resolved with HEAD or GET. Do not send a different body to an existing manifest key.

## Read

The function is `peekbox_store::view::visible_view`.

1. LIST the manifest keys for the mailbox.
2. Load each object. Skip a manifest that is not valid JSON or that fails validation.
3. Skip a manifest that is not complete. The reader never emits an entry from an incomplete manifest.
4. A manifest with no child in the complete set is not confirmed. The reader does not use it as the visible tip.
5. Walk from parent 0. At each step, take confirmed children that extend the current entries. Follow the lowest key. If that set has more than one child, record a fork and still follow the lowest key.
6. Emit every `jmap_id` from the other confirmed manifests too.
7. The wire uid is the stored uid from the lowest-key confirmed manifest that contains that `jmap_id`, when that integer is still free. When the integer is already used, the wire uid is `peekbox_store::uid::synth_uid`.
8. `synth_uid` is FNV-1a 32-bit with offset `2166136261` and prime `16777619`, then the high bit is set. A collision with a uid already in the view tries the hash of `jmap_id` plus one trailing NUL, then two NULs, then three. A fourth collision is `UidCollision`.
9. A fork is also true when two complete manifests share a `parent`, or when `parent` is not the sequence of the previous manifest on this walk.
10. The IMAP snapshot is this view. Sequence numbers follow the wire uid order. `UIDVALIDITY` is 1.

The subset property: take a set of confirmed manifests `S`. Add manifests whose keys are all greater than every key in `S`. Every `jmap_id` visible in `S` stays visible. It keeps the same wire uid.

A new key that sorts before a key the reader already has is outside that property. TLA config `Reorder` checks it. A counterexample is a finding. Do not drop the invariant.

The pointer may prefetch one GET. The choice still comes from the LIST.

On a fork the server adds one to `peekbox_manifest_fork_total`. Labels are `account` and `mailbox`.

Alert rule:

```text
sum by (account, mailbox) (increase(peekbox_manifest_fork_total[5m])) > 0
```

The alert means two writers committed one mailbox. Run one pull for that account. The next commit merges the fork.

A cache may store a manifest by its key and a blob by its hash. Loss of the cache does not change the view. The reader LISTs again on each command.

## Rust split

`ReadStore` has list manifests, load manifest, head blob, get blob, and load the mailbox list.

`CommitStore` has put blob, commit mailbox, commit mailbox list, and commit contacts.

The server crate uses `ReadStore` only.

## Backend

Tests use an in-memory backend that can fail a PUT, drop a response, hide a key until a flush, and make a lower key visible after a higher key. A second test uses a real S3 endpoint when one is available on this Mac. Record which endpoint.
