# removal handoff

Branch: removal-e2e
Spec commit: c500fb02118bc102c37dac718cf79066d9f26630
Branch tip: 705da4e7c511ef9ace510ecd47a17e6ad8ec7a62
Base: e3d9b195e386ce38ac43e43e9fd096487a2eeee3
The commit after that tip only writes this line. It does not change the spec.

The Rust view did not change. The Rust tests stay.
The view is the newest confirmed snapshot, plus each manifest that descends from it.
An omitted id leaves the folder. That is not a fork.
A remaining id keeps the uid from its oldest key.

docs/STORAGE.md item 5 matches the Removal section.
The subset sentence says an omitted id leaves. A remaining id keeps its uid.
When the read does not cover the pin, that is a store error. Keep the pin.
A snapshot that omits an id is not that error.

Changed invariants in spec/tla/PeekboxStore.tla:
- MsgStable. A seen id may leave. A remaining id keeps its uid. Reorder stays outside this rule.
- SnapOmits. The operator is FALSE. An omitted id is not a fork.
ShareParent, ShareConfirm, and OffChain stay. ChainStays no longer excludes an omitted id.
SANY parsed the module. TLC did not run.

Tests:
- view::tests::a_newer_snapshot_omits_an_id_and_is_not_a_fork
- view::tests::an_older_snapshot_id_is_absent
- view::tests::a_newer_snapshot_drops_an_older_id

Fork tests that still pass:
- view::tests::two_confirmed_siblings_fork_and_keep_both_ids
- view::tests::two_complete_confirms_that_share_a_parent_are_a_fork
- view::tests::a_shared_parent_keeps_the_lowest_key_flags

Taste: crates/peekbox-store/src/view.rs isolate gold, perf gold, read gold.
L0 visible_view
L1   read_chain
L2     finish
L3       assign_uids
L4         live_ids core

The prune paragraph still says later manifests only extend the entry list.
`mailbox` still returns shrunk when a pin id is absent. It does not special-case a snapshot omit.
