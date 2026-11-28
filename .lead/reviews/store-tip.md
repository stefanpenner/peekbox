tip: 8d580f83e8812ec215639f3c1fdd0056b62110ed
verdict: NO-GO
tests: 35 passed, 0 failed
model: A blob key is the SHA-256 of the raw message. A mailbox, the mailbox list, and contacts each have their own sequence. A confirm points at one data manifest and holds the four JMAP tokens. A delta has no tokens. Resume uses the newest confirm or confirmed snapshot in that one tree. A shared parent in that tree is a fork, and prune deletes only an old mail manifest.
direction: further. Resume compares sequence numbers across trees that the layout keeps apart. The view also fails to return on a parent cycle.
holds: ReadStore has no put and no delete. select_prune keeps a key only when seq is below retained_seq and the age is above retention_secs. An age equal to retention_secs is not selected. Delete refuses a blob key. The read path does not send PUT or DELETE. No code writes state/{account}/pull.json.

| sev | cause | finding | evidence |
| P0 | breaks model | Resume returns Fork after two normal mailbox commits. It also returns Fork when the mail confirm PUT fails after a mailbox-list commit. A writer that stops on Fork does not commit again. | `resume.rs:87` compares parent numbers only. `memory.rs:204` adds list heads and contact heads to the mail rows. Probe: commit `box`, then `other`, result Fork. Probe: commit the list, fail the mail confirm PUT, result Fork. `memory.rs:578` uses one mailbox, so that test still passes. |
| P0 | edge case | The reader does not return when confirmed manifests form a parent cycle. The shape check allows a parent seq above the manifest seq. | `view.rs:169` walks with no visited set. `manifest.rs:207` accepts seq 5 parent 7, seq 6 parent 5, and seq 7 parent 6. Those three objects did not return from `visible_view` within 1 second, and the call did not panic. |
| P1 | breaks model | A delta with `jmap_state` set to null is valid. The contract says a delta has no `jmap_state` field. | `manifest.rs:379` turns null into None. Probe: that body parses as Ok(Delta). `manifest.rs:459` rejects only an object value. |
| P1 | breaks model | The contact tip is the highest confirmed seq. Mail and the mailbox list follow the lowest key. | `catalog.rs:566` uses max seq. `view.rs:191` and `catalog.rs:384` follow the lowest key. |
| P1 | error path | A bad admin object becomes a prune time of 0. The parse error is dropped. | `commit.rs:401` and `commit.rs:417` use unwrap_or with last_prune_unix 0. No test feeds a bad admin body. |

errors:
| failure point | error | expected or bug | handled at | context | test |
| confirm PUT | Io | expected | `commit::mailbox` returns the error | memory detail is "put failed" and has no key | `crash_before_confirm_does_not_advance_state` covers one mailbox only |
| admin JSON | invalid JSON | expected | `prune_interval_due` and `write_admin` | the error is dropped and the time becomes 0 | none |
| parent cycle in `visible_view` | the call does not return | bug | not handled | no error | none |
| delta `jmap_state` null | the body should be invalid | bug | `Manifest::parse` returns Ok | no error | the delta test does not use null |

tla: skip. The tree has no TLA spec. STORAGE.md names Reorder, and that config is not in the tree. I ran the resume states instead.
