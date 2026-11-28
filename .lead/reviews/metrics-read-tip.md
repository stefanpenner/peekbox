tip: dde18087caa6b8d251bfa89d9795e4618ab162b5
verdict: GO
model: A mailbox read builds one view. The view rules stay the same. A read that sees a fork adds 1 to `peekbox_manifest_fork_total`. The list uses the newest manifest write time as the age. No write time leaves that gauge unset. The prune counter adds only the increase in `pruned_total`. A smaller total adds nothing.
direction: closer. The three records now follow that contract. `visible_view` is not in the diff.

| sev | cause | finding | evidence |

errors:
| failure point | error | expected or bug | handled at | context | test |
| the view has a fork | one fork observation | expected | `read.rs:25` calls `note_fork`. `store.rs:183` adds 1 | the account and the mailbox are the labels | `one_fork_read_adds_one_to_the_fork_total` fails when the add is removed. A second read expects 2 |
| the same `pruned_total` or a smaller one | no increase | expected | `store.rs:163` returns when `total` is not above the last total | the counter stays at the last total | `a_prune_total_read_twice_stays_at_that_total` expects 4, then 4, then 4 after total 3, then 6 |
| a manifest has a write time | age is now minus that time | expected | `store.rs:127` uses the max `written_unix` | the gauge is that age. `0` is not written when the time is absent | `one_manifest_written_time_sets_the_manifest_age` fails when the age is missing or is not that difference |
| the list has no write time | the age gauge stays unset | expected | `store.rs:127` returns when every `written_unix` is absent | the text has no `peekbox_manifest_age_seconds{` line | `a_missing_written_time_leaves_the_age_unset` fails when the gauge is set, including to 0 |
| the manifest list fails | io | expected | `store.rs:178` returns the error before `note_mailbox` | the garage error sample is recorded. Age and prune stay unchanged | none. The same return was already on the list path |

tla: skip. `visible_view` is unchanged. TLC was not run.
