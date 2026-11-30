# removal handoff

Branch: removal-e2e
Base: e3d9b195e386ce38ac43e43e9fd096487a2eeee3
Spec commit: c500fb02118bc102c37dac718cf79066d9f26630
Code commit: 432ec8c492e370cdc5cb6c9ded5ac814f6319b02

The Rust view did not change. `live_ids` stays.
The view is the newest confirmed snapshot, plus each manifest that descends from it.
An omitted id leaves the folder. That is not a fork.
A remaining id keeps the uid from its oldest key.

docs/STORAGE.md item 5 matches the Removal section.
A prune does not change the view. A later snapshot may omit an id. A later manifest that descends from that snapshot may add an id. Blobs remain.

Pin rule in `read.rs` `mailbox`:
A pin id in the view is covered.
A pin id in no loaded manifest is shrunk. The caller pin set stays.
A pin id that a loaded manifest contains, and that the view omits, is not shrunk.
An empty view is Ok when the omitted id was on an older loaded manifest.
`hide_key` removes the key from the list. The hidden-key test still returns shrunk.
The empty-view guard stays. That guard is for a partial read.

FETCH, SEARCH, and STATUS take `&mut self`.
They run the exists update first. Those bytes go before the command data.
A store error from that update is `NO` store. The session does not send the command data after that error.
The fetch test asks for UID and FLAGS. FLAGS alone does not put the uid on the wire.

`PinOk` in spec/tla/PeekboxStore.tla:
A young pin may lose an id that the newest snapshot omits.
A member that the snapshot still holds stays in the view.
`PinOk` is not TRUE.
MsgStable, SnapOmits, ShareParent, ShareConfirm, and OffChain stay.
SnapOmits is FALSE. An omitted id is not a fork.
SANY parsed the module. TLC did not run.

Tests that stay:
- view::tests::a_newer_snapshot_omits_an_id_and_is_not_a_fork
- view::tests::an_older_snapshot_id_is_absent
- view::tests::a_newer_snapshot_drops_an_older_id
- memory::tests::a_missing_get_lists_again_and_a_smaller_set_keeps_the_pin
- the_session_pins_the_mailbox_and_idle_ends_at_max_pin_secs

New tests:
- memory::tests::a_loaded_omit_is_not_a_pin_error
- memory::tests::an_empty_snapshot_is_not_a_pin_error
- the_only_message_leaves_and_noop_expunges
- fetch_expunges_the_first_message_and_keeps_the_uid

`rustcheck --clippy` passed in crates/peekbox-store and in crates/peekbox-imap.

Taste: crates/peekbox-store/src/view.rs isolate gold, perf gold, read gold.
L0 visible_view
L1   read_chain
L2     finish
L3       assign_uids
L4         live_ids core
