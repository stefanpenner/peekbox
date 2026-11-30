# removal handoff

Branch: removal-e2e
Code commit: f0d2a27438439e10ee708fd435d8518fde066eb4
Pin code commit: f874b42855f1aa01253ea6a0dd1e7c965caf66d0

The chain tip supplies the ids. The tip may be a delta, a snapshot, or a confirm.
An id the tip omits leaves the folder. An ancestor snapshot does not put that id back.
That omission is not a fork.
A fork keeps an id that a confirmed sibling holds.
A remaining id keeps the uid from its oldest key.
`UIDNEXT` stays the visible manifest value.

docs/STORAGE.md item 5 matches the Removal section.
A prune does not change the view. A later delta may omit an id. A later manifest may add an id.

Changed operators in spec/tla/PeekboxStore.tla:
- Kids. A child may omit an id. Extends is gone.
- Walk. The tip keeps the child entries.
- Members. The served set is the chain tip, plus a confirmed sibling the walk did not follow.
- Src1. An id the tip omits leaves. Src2 matches Src1.
- PinOk. A young pin may lose an id the chain tip omits. A member the tip holds stays in the view. A fork side that holds an id stays. PinOk is not TRUE.
ShareParent, ShareConfirm, OffChain, MsgStable, and SnapOmits stay.
SnapOmits is FALSE. SANY parsed the module. TLC did not run.

Pin rule in `read.rs` `mailbox` stays:
A pin id in the view is covered.
A pin id in no loaded manifest is shrunk. The caller pin set stays.
A pin id that a loaded manifest contains, and that the view omits, is not shrunk.
The hidden-key test still returns shrunk.

New tests:
- view::tests::a_later_confirmed_delta_omits_an_id_and_is_not_a_fork
- view::tests::a_later_confirmed_delta_with_no_entries_is_empty

Tests that stay:
- view::tests::two_confirmed_siblings_fork_and_keep_both_ids
- view::tests::a_newer_snapshot_omits_an_id_and_is_not_a_fork
- view::tests::an_older_snapshot_id_is_absent
- view::tests::a_newer_snapshot_drops_an_older_id
- memory::tests::a_missing_get_lists_again_and_a_smaller_set_keeps_the_pin

`rustcheck --clippy` passed in crates/peekbox-store.

Taste: crates/peekbox-store/src/view.rs isolate gold, perf gold, read gold.
L0 visible_view
L1   read_chain
L2     finish
L3       assign_uids
L4         live_ids
L5           live_indexes core
