# TLA handoff

Branch `tla`. Model commit: `888f20784ee2e4737636f0014b4191991dd23239`. The model is hand-written. `specgen` cannot emit it. It skips records, sets, `CHOOSE`, and `[]`.

Files:

- `spec/tla/PeekboxStore.tla`
- `spec/tla/Prefix.cfg`
- `spec/tla/Reorder.cfg`

Scope: one mailbox, two writers, two messages. A confirm stores the only JMAP token. There is no `pull.json`. The pointer is a hint. Time jumps from 0 to 3. `Retention = 2`. `MaxPin = 1`. The synth wire uid is the constant 3, not FNV.

## Commands

```
tlc -w 8 -c spec/tla/Prefix.cfg spec/tla/PeekboxStore.tla
tlc -w 8 -c spec/tla/Reorder.cfg spec/tla/PeekboxStore.tla
```

TLC stopped at the first violation. The queue was not empty. These counts are for that run.

## Prefix

- Status: fail
- Invariant: `WireStable`
- Generated states: 92124
- Distinct states: 25592
- Depth: 12

Trace: w1 writes snapshot seq 1 while its blob is hidden. w2 sees an empty view. w2 writes snapshot seq 3 with parent 0. The reader emits message 1 with wire uid 1. The blob for message 2 then appears. The reader starts at snapshot seq 3 and does not load seq 1. Message 1 is gone.

The same trace also breaks `MsgStable` and `PinOk`. The pin age is still 0. TLC did not report those two names because `WireStable` is earlier in the config.

## Reorder

- Status: fail
- Invariant: `WireStable`
- Generated states: 73646
- Distinct states: 17235
- Depth: 11

Trace: both writers use seq 1. The reader emits message 2 with wire uid 1. The lower key for message 1 becomes visible later. Message 2 stays. Its wire uid becomes 3.

## Other invariants

TLC did not finish either graph. On every state before the error state, these invariants held:

- `TypeOK`
- `NoIncomplete`
- `ChainUid`
- `UidValid`
- `ServerNoWrite`
- `BlobsKept`
- `ForkDetected`
- `PruneSafe`
- `RetentionWindow`
- `StateNeverAheadOfData`

`ForkDetected` held. Two snapshots with parent 0 are a fork. The keys stay distinct. Resume returns `fork`. It does not pick one token. No confirm body is overwritten.

The invariants were not weakened.
