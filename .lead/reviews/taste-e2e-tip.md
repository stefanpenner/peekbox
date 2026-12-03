GO aeff9a9a783b1e70eefdc2a97aeeec090a541324

tip: aeff9a9a783b1e70eefdc2a97aeeec090a541324
verdict: GO
model: The server reads the Garage bucket. Mail ids come from the chain tip. An ancestor does not restore an omitted id. A fork keeps both sibling ids. A list or contact document with no child is not visible, and the next commit does not copy its rows. A confirmed list snapshot that omits an id still keeps that id. `pin_lost` is true only when the id is absent from the view and from every parsed manifest. `structure` still reads the same header text.
direction: neutral. The diff removes copies and extra scans. The view rules stay the same.

| sev | cause | finding | evidence |
| P2 | other | The tip commit only records the handoff. The code commit is `ff1147c0`. | `.lead/handoff-taste.md:5` `aeff9a9a783b1e70eefdc2a97aeeec090a541324` |

errors:
| failure point | error | expected or bug | handled at | context | test |
| pin id check | Shrunk | expected | `mailbox` returns Err when `pin_lost` is true | `known` is the ids on kept manifests plus the ids on the rest. The predicate is the same. | `a_loaded_omit_is_not_a_pin_error` |

tla: skip. TLC did not run in this review.
