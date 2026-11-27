# TLA handoff

Branch `tla`. Rebased onto `dd4597be095c23a3f52e03ea535e6d6efe37e2a6`. Spec commit: `69327db50dc1320c30072168a538257511193536`. The model is hand-written. `specgen` does not apply. It skips records, sets, `CHOOSE`, and `[]`. Exit code 1.

The reader matches `docs/STORAGE.md` after `fe40d57`.

- The visible set is the union of every complete manifest. A newer snapshot does not hide an older complete manifest.
- The IMAP wire uid is fixed for the message. Message 1 uses 3. Message 2 uses 4. It is not the stored uid.
- Prune deletes a manifest only when its sequence is below the snapshot, its age is above retention, and every message on it is also on the snapshot.

`WireStable`, `MsgStable`, and `PinOk` stay. `WireStable` now requires the synth uid. A stored uid of 1 or 2 is not that synth. The check fails if the view emits the stored uid. `PruneSafe` records the retained snapshot's messages. Each pruned manifest's messages are a subset of that set. The check fails if prune drops that requirement.

Files:

- `spec/tla/PeekboxStore.tla`
- `spec/tla/Prefix.cfg`
- `spec/tla/Reorder.cfg`

Scope: one mailbox, two writers, two messages. Time jumps from 0 to 3. `Retention = 2`. `MaxPin = 1`.

## Commands

```
tlc --parse /Users/stef/.worktrees/peekbox/tla/spec/tla/PeekboxStore.tla
tlc -w 8 --raw -c /Users/stef/.worktrees/peekbox/tla/spec/tla/Prefix.cfg /Users/stef/.worktrees/peekbox/tla/spec/tla/PeekboxStore.tla -- -metadir /tmp/tlc-prefix-teeth4
tlc -w 8 --raw -c /Users/stef/.worktrees/peekbox/tla/spec/tla/Reorder.cfg /Users/stef/.worktrees/peekbox/tla/spec/tla/PeekboxStore.tla -- -metadir /tmp/tlc-reorder-teeth4
specgen -o /tmp/peekbox-specgen-union /Users/stef/.worktrees/peekbox/tla/spec/tla/PeekboxStore.tla
```

Both searches finished. The queue was empty. No invariant failed.

## Prefix

- Status: pass
- Generated states: 3201832
- Distinct states: 792747
- Depth: 20
- Fingerprint collision estimate: 1.0E-7 optimistic, 2.0E-8 on the actual fingerprints

## Reorder

- Status: pass
- Generated states: 6173087
- Distinct states: 1158283
- Depth: 20
- Fingerprint collision estimate: 3.1E-7 optimistic, 6.5E-8 on the actual fingerprints

## Invariants

Each invariant holds on the full graph for Prefix and for Reorder:

- `TypeOK`: pass
- `NoIncomplete`: pass
- `ChainUid`: pass
- `UidValid`: pass
- `WireStable`: pass
- `MsgStable`: pass
- `ServerNoWrite`: pass
- `BlobsKept`: pass
- `ForkDetected`: pass
- `PruneSafe`: pass
- `PinOk`: pass
- `RetentionWindow`: pass
- `StateNeverAheadOfData`: pass
