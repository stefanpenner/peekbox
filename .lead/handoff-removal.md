# removal handoff

Branch: removal-e2e
Code tip: 37ee0de03f224201878539c814b3a6ab8b0299fe
Base: e3d9b195e386ce38ac43e43e9fd096487a2eeee3
This note is the next commit. It does not change the code.

The view is the newest confirmed snapshot, plus each manifest that descends from it.
An omitted id is absent. That is a removal, not a fork.
A remaining id keeps the uid from its oldest key. A flag change keeps that uid.
UIDNEXT stays the uidnext on the visible manifest. The view does not change UIDVALIDITY.

Tests:
- view::tests::a_newer_snapshot_omits_an_id_and_is_not_a_fork
- view::tests::an_older_snapshot_id_is_absent
- view::tests::a_newer_snapshot_drops_an_older_id

Fork tests that still pass:
- view::tests::two_confirmed_siblings_fork_and_keep_both_ids
- view::tests::two_complete_confirms_that_share_a_parent_are_a_fork
- view::tests::a_shared_parent_keeps_the_lowest_key_flags

Before the fix, the omit test returned A and B.
After the fix, the view has only B. The uid is 2. The fork flag is false.
Command: rustcheck crates/peekbox-store --clippy
Result: PASS. fmt, clippy, and the crate tests were ok.

TLA: the comment above Src1 in spec/tla/PeekboxStore.tla.
MsgStable still requires a seen id to stay served. SnapOmits still marks an omit as a fork.
TLC did not run.
Read item 5 in docs/STORAGE.md still says every complete manifest contributes its id.
The Removal section says an omitted id leaves the folder. Blobs stay.

Taste: crates/peekbox-store/src/view.rs isolate gold, perf gold, read gold.
L0 visible_view
L1   read_chain
L2     finish
L3       assign_uids
L4         live_ids core
