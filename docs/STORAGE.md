# Storage contract v1

Version: 1. Date: 2026-11-27. Owner: peekbox.

This file is the Garage layout for mail. The pull tool `jhoard` writes it. The peekbox server reads it. The same rules are in `~/src/jhoard/.lead/GARAGE-CONTRACT.md`.

jhoard addendum 2 says a reader picks the highest manifest number. This file does not do that. A reader loads one pointer object. Peekbox owns this spec.

## Words

A blob is the raw RFC 5322 bytes of one message. The bytes have no added header and no compression.

A blob key is the SHA-256 of those bytes. The hex form is 64 lowercase hex characters.

A snapshot is one pointer object plus the one manifest that the pointer names.

A generation is a decimal integer. The first commit uses generation 1. The number has no leading zero.

The prefix is an optional key prefix. It has no leading slash and no trailing slash. An empty prefix means the key starts at the bucket root. A non-empty prefix is followed by one slash.

An account token and a mailbox token match `^[A-Za-z0-9_-]{1,128}$`. Any other id is stored as `x` plus the lowercase hex of its UTF-8 bytes. The Rust function is `peekbox_store::key::path_id`.

## Keys

```text
{prefix}/blobs/sha256/{hh}/{hex}
{prefix}/manifests/{account}/{mailbox}/{generation}.json
{prefix}/pointers/{account}/{mailbox}
{prefix}/mailboxes/{account}/snapshots/{generation}.json
{prefix}/mailboxes/{account}/pointer
{prefix}/contacts/{account}/blobs/sha256/{hh}/{hex}
{prefix}/contacts/{account}/snapshots/{generation}.json
{prefix}/contacts/{account}/pointer
```

`{hh}` is the first two characters of `{hex}`.

The server does not read the `contacts/` tree. The writer still follows this layout for contacts.

## S3 use

The API is S3 only. There is no K2V. Use path-style URLs. The region string is `garage`. The endpoint comes from config.

One PUT stores a whole object or it does not store that object. A later GET returns the whole old body, the whole new body, or a not-found. A GET does not return a prefix of a PUT.

Garage accepts `If-None-Match` on GET and HEAD. This contract does not require `If-None-Match` on PUT. Correctness comes from the rules below.

The writer sends only HEAD, GET, and PUT. The writer does not send DELETE. The writer does not send a PUT that replaces a blob key or a manifest key.

The reader sends only HEAD and GET.

One writer process owns one prefix. Two writers are outside this version.

## Pointer

The mailbox pointer is one small UTF-8 JSON object.

```json
{"v":1,"generation":1,"manifest":"manifests/acct/box/1.json","uidvalidity":1}
```

`manifest` is the key under the prefix. It has no leading slash. `generation` matches the file name. `uidvalidity` matches the manifest.

The mailbox-list pointer uses `snapshot` in place of `manifest`.

```json
{"v":1,"generation":1,"snapshot":"mailboxes/acct/snapshots/1.json"}
```

## Manifest

```json
{
  "v": 1,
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

- `v` is 1. Unknown fields are an error.
- `account` and `mailbox` are the path tokens in the key.
- `uidvalidity` is an integer greater than or equal to 1.
- `uidnext` is an integer greater than or equal to 1.
- `entries` is sorted by `uid` ascending. Each `uid` appears once.
- Each `uid` is greater than or equal to 1 and less than `uidnext`.
- `blob` is 64 lowercase hex characters.
- `size` is the byte length of that blob.
- `jmap_id` is unique in the mailbox. It is 1 to 200 UTF-8 bytes and it has no NUL.
- `internaldate` matches `^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$`.
- `flags` is sorted by raw byte order. Each flag is unique.
- A flag matches `^(\\[A-Za-z][A-Za-z0-9]{0,30}|[A-Za-z0-9$][A-Za-z0-9$_.-]{0,30})$`.
- The flag `\Recent` is an error in a manifest.

`uidvalidity` does not change for the life of the mailbox. The first empty mailbox uses `uidvalidity` 1 and `uidnext` 1 and an empty `entries` list.

## Mailbox list

```json
{
  "v": 1,
  "account": "acct",
  "mailboxes": [
    {"id": "box", "name": "INBOX", "role": "inbox"}
  ]
}
```

`mailboxes` is sorted by `id`. Each `id` is a mailbox token. Each `name` is non-empty UTF-8. A name has no `/`, no ASCII control byte, no `*`, and no `%`. `role` is `inbox` or null. At most one row has role `inbox`.

A later list contains every earlier mailbox id. A later list may change `name` or `role`. It does not remove an id.

## Contacts

```json
{
  "v": 1,
  "account": "acct",
  "entries": [
    {"id": "C1", "vcf": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", "json": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"}
  ]
}
```

`entries` is sorted by `id`. A later snapshot contains every earlier id. Blobs use the same SHA-256 rule. The IMAP server ignores this tree.

## Commit

The writer uses this order.

1. GET the pointer. A missing pointer means generation 0 and an empty manifest. `uidvalidity` is 1.
2. For each raw message, compute SHA-256. HEAD the blob key. If the key is absent, PUT the bytes. If the key is present and the size matches, do not PUT. If the key is present and the size differs, stop with an error.
3. HEAD the new manifest key. If it exists, stop with an error. PUT the new manifest. GET it. Confirm that the body parses and that it matches the bytes you sent.
4. PUT the pointer as one object. GET the pointer. Confirm that `generation` is the new value. Return ack only after this GET matches.
5. A crash before step 4 can leave a manifest that no pointer names. That manifest is not visible. The next commit uses a new generation. Do not delete the orphan.

A lost PUT response is resolved with HEAD or GET. Do not send a second body to a blob key or a manifest key.

After a PUT of a blob, the writer HEAD or GET that blob before the manifest PUT. The manifest names only blobs that this check has confirmed.

The pure merge is `peekbox_store::merge::merge`. The commit path calls it. The rules are in `docs/PURE.md`.

Visible entries do not disappear. A move adds an entry in the destination mailbox and keeps the old entry. A flag change writes a new manifest with the same uid and the same blob.

## Read

1. GET the mailbox-list pointer, then GET that snapshot.
2. At the start of one IMAP command, GET the mailbox pointer, then GET that manifest. That pair is the snapshot for the whole command.
3. GET a blob only by a hash that this snapshot names.
4. A missing pointer means the mailbox does not exist.
5. A missing manifest, a manifest that fails validation, or a missing blob is a hard error for that command. The reader emits no partial mailbox.
6. The reader does not repair, delete, or rewrite an object.

A cache may store a manifest by its key and a blob by its hash. Loss of the cache does not change results. The pointer is loaded again on each command.

## Rust split

`ReadStore` has load pointer, load mailbox list, load manifest, head blob, and get blob.

`CommitStore` has put blob, commit mailbox, commit mailbox list, and commit contacts.

The server crate uses `ReadStore` only. It does not depend on a commit function.

## Backend

Tests use an in-memory backend that can fail a PUT, drop a response, and hide a key until a flush. A second test uses a real S3 endpoint when one is available on this Mac. Record which endpoint.
