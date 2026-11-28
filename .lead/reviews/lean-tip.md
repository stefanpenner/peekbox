tip: 3a8df3aa4135cf72fe4e81d364f58cd343490cd7
verdict: NO-GO
model: Manifest records are deltas, snapshots, and confirms. Resume returns none when no candidate remains. A shared parent returns a fork and not a token. Otherwise the token is the state of the highest seq, then the lowest key. A returned confirm has its parent in the input, and the parent seq is lower. Prune selects a record only when its seq is below the retained seq and its age is above the retention time.
direction: closer. The defs follow those rules. Two named errors have no theorem, so the removal of either check still leaves the proofs closed. visible_view is not a Lean target. PURE points that function at the storage contract.

build: PASS. `lake build` in `spec/lean` completed 22 jobs. The Lean sources have no `sorry`, no `admit`, and no `axiom`.
vectors: `spec/vectors/prune.json` and `spec/vectors/resume.json` match the rows in `docs/PURE.md`.

| sev | cause | finding | evidence |
| P1 | error path | A number above 4294967295 is a parse error, and no theorem states that rule. Remove the guard in `parseDigits` and the current proofs still build. | docs/PURE.md:53, spec/lean/Peekbox/Seqset.lean:31, spec/vectors/seqset.json:12 |
| P1 | error path | The storage contract says the flag `\Recent` is an error, and no theorem states that rule. Remove the `recentFlag` test and the current proofs still build. | docs/STORAGE.md:120, spec/lean/Peekbox/Merge.lean:65 |
| P3 | confusion | `syncState_fork_not_token` only says a fork result is not a token result. It does not mention a shared parent. `syncState_shares_parent_not_token` proves that case. | spec/lean/Peekbox/Resume.lean:178, spec/lean/Peekbox/Resume.lean:189 |

errors:
| failure point | error | expected or bug | handled at | context | test |
| parseDigits | number above 4294967295 | expected | `parseDigits` returns none | the digit list | none |
| validFlag | flag `\Recent` | expected | `validFlag` is false, then merge returns `badFlag` | the flag text | none |
| merge check | empty id, bad blob, bad date, other bad flag | expected | merge returns `MergeError` | the error constructor | `merge_rejects_empty`, `merge_rejects_bad_blob`, `merge_rejects_bad_date`, `merge_rejects_bad_flag` |
| parseSet | empty text, leading zero, broken comma | expected | `parseSet` returns none | the input text | `parseSet_empty`, `parseBound_zero`, `seqset_vector` |
| syncState | no candidate, or a shared parent | expected | result none or fork | the manifest list | `syncState_nil`, `syncState_shares_parent_fork`, `resume_vector` |

tla: skip. The tip proves pure functions. The TLA skill does not apply to those proofs. The storage machine is not in this tip.
