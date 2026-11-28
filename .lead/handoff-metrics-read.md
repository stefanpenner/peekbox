# metrics-read handoff

Branch: metrics-read
Base: e5084a500af2ea438a4dd6d28a296c94e30fbad8
Series tip: 106fb88257b63d20cad031c4c24edbee27cb3c60
This file is the branch tip commit. Its parent is the series tip.

Test command: rustcheck crates/peekbox --clippy
Result: PASS fmt ok · clippy ok · test ok

Test command: rustcheck crates/peekbox-store --clippy
Result: PASS fmt ok · clippy ok · test ok

Clippy command: cargo clippy --manifest-path crates/peekbox/Cargo.toml --all-targets -- -D warnings -W clippy::pedantic
Clippy result: clean

Clippy command: cargo clippy --manifest-path crates/peekbox-store/Cargo.toml --all-targets -- -D warnings -W clippy::pedantic
Clippy result: clean

Code-taste grade: gold
Fail marks: none

| file | isolate | perf | read | note |
| crates/peekbox/src/store.rs | gold | gold | gold | one list records count, age, and the prune increase |
| crates/peekbox-store/src/read.rs | gold | gold | gold | one read reports the fork once |
| crates/peekbox-store/src/store.rs | gold | gold | gold | the default list has no object time |
| crates/peekbox-store/src/memory.rs | gold | gold | gold | the list returns the stored written time |
| crates/peekbox-store/src/s3.rs | gold | gold | gold | the list returns the stored written time |

Spine: one mailbox read records a fork, the prune increase, and the manifest age.

```
crates/peekbox/src/store.rs
L0 list_manifests
L1   note_mailbox
L2     note_count
L3       set_manifest_count core
L2     note_age
L3       set_manifest_age core
L2     note_admin
L3       note_pruned
L4         inc_manifest_pruned core

crates/peekbox-store/src/read.rs
L0 mailbox
L1   visible_view
L1   note_fork
L2     inc_manifest_fork core
```

A fork read adds one to peekbox_manifest_fork_total.
A second read of that fork adds one more.
The read does not add one for each manifest key.
One admin object with pruned_total 4, read twice, leaves the counter at 4.
A smaller total adds nothing.
A later total of 6 leaves the counter at 6.
One manifest with a known written time sets peekbox_manifest_age_seconds.
A missing written time leaves that gauge unset.
The list still sets the manifest count.
The admin object still sets the last prune time.

Tests:
- one_fork_read_adds_one_to_the_fork_total
- a_prune_total_read_twice_stays_at_that_total
- one_manifest_written_time_sets_the_manifest_age
- a_missing_written_time_leaves_the_age_unset
