tip: b69ca66b76db3f5ee834c57afe28e4dd9081fcdb
verdict: NO-GO
tests: 41 passed, 0 failed
model: A mailbox, the mailbox list, and contacts each have their own sequence. Resume compares a parent inside one tree. The visible id set is the union of every complete manifest. The wire uid is synth_uid of that id. Prune keeps a manifest whose id is missing from the retained snapshot. A delta has no jmap_state field. Null is not an absent field.
direction: closer. The old fork, cycle, contact tip, and admin holes are closed. A list delta and a contact delta still accept null.

| old finding | status | evidence |
| Two mailbox commits do not return Fork. | closed | `memory.rs:628` commits `box` and then `other`. The result is State `s2`. `resume.rs:53` compares a parent inside one tree. |
| A list commit plus a failed mail confirm does not return Fork. | closed | `memory.rs:646` returns State `s1` after the confirm PUT fails. |
| `visible_view` returns on a parent cycle. | closed | `manifest.rs:211` rejects a parent seq that is not below the manifest seq. `view.rs:177` stops when a key repeats. `view.rs:565` returns. |
| A delta with `jmap_state` null is invalid. | open | `manifest.rs:357` rejects null on a mail manifest. `catalog.rs:935` and `catalog.rs:956` still decode null as no state. Probe: a list delta with null becomes the tip. Its id `b` is visible. |
| The contact tip follows the lowest key. | closed | `catalog.rs:576` sorts the children by key. `memory.rs:730` expects parent 2, not the higher branch. |
| A bad admin body is a parse error. | closed | `commit.rs:425` returns invalid. `memory.rs:687` feeds `nope` and expects Invalid. |

| new rule | status | evidence |
| The visible set is the union of every complete manifest. | holds | `view.rs:70` assigns ids from every loaded manifest. `view.rs:400` keeps id `A` from an older complete snapshot. |
| The wire uid is `synth_uid` of the id only. | holds | `view.rs:272` replaces the stored uid. `view.rs:556` expects the synth uid and not the stored uid 1. |
| `select_prune` requires the id subset of the retained snapshot. | holds | `prune.rs:45` skips an id that the snapshot lacks. The vector keeps out id `Z`. `commit.rs:149` passes the snapshot ids. |

errors:
| failure point | error | expected or bug | handled at | context | test |
| list or contact delta with `jmap_state` null | the body should be invalid | bug | `parse_list` and `parse_contact` return Ok | no error | none |
| bad admin body | invalid JSON | expected | `read_admin` | detail is "admin" and the key is absent | `a_bad_admin_body_is_an_error` |

tla: skip. The tree has no TLA spec. STORAGE.md names Reorder, and that config is not in the tree.
