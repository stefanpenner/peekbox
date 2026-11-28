tip: 68ee465cd35e32f38e1f13226dcd28e6881c8077
verdict: GO
model: A blob is the raw message bytes. The writer stores the blob under the SHA-256 key.
A manifest is complete when every named blob exists and the size matches. The reader skips an incomplete manifest.
The reader skips a manifest that is not valid JSON.
The visible set is the union of every complete manifest. A newer snapshot does not hide an older id.
The pointer is a hint. The reader chooses the snapshot from the manifest list.
direction: closer. The new tests fail when the reader emits a message with a missing blob or trusts the pointer.

| sev | cause | finding | evidence |
| --- | --- | --- | --- |

errors: none. The change adds tests and a handoff. It adds no production failure point.

tla: skip. The brief says skip. The change adds no state machine.
