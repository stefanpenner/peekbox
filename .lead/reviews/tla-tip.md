tip: ee33f862965d364a62b45e153accbdedaf7f61e9
verdict: NO-GO
model: One mailbox has two writers and one reader. The visible set is the union of every complete manifest. Message 1 has wire uid 3. Message 2 has wire uid 4. A stored uid is not a wire uid. Prune may delete a manifest only when its seq is below the newest snapshot, its age is above retention, and each of its messages is on that snapshot. A live pin keeps every message it saw.
direction: further. The union matches the storage contract. The wire-uid check can no longer fail.

| sev | cause | finding | evidence |
| P1 | breaks model | WireStable and MsgStable are one check. The wire uid is a constant, so a change of wire uid is not a reachable state. | spec/tla/PeekboxStore.tla:194 spec/tla/PeekboxStore.tla:603 docs/STORAGE.md:185 |
| P1 | breaks model | PruneSafe does not require each pruned message to be on the retained snapshot. Its age test and its seq test repeat the prune action. | spec/tla/PeekboxStore.tla:622 spec/tla/PeekboxStore.tla:426 docs/STORAGE.md:199 |

errors: none. Both searches ended with an empty queue. No invariant failed.

tla: done. Prefix generated 3201832 states, found 792747 distinct states, and reached depth 20. Reorder generated 6163315 states, found 1155091 distinct states, and reached depth 20. TypeOK, NoIncomplete, ChainUid, UidValid, WireStable, MsgStable, ServerNoWrite, BlobsKept, ForkDetected, PruneSafe, PinOk, RetentionWindow, and StateNeverAheadOfData passed on both graphs.
