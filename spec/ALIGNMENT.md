# Alignment

Each theorem is in namespace `Peekbox`. The Rust crate `peekbox_imap` is not in the tree. The names below are the names the theorems use.

## peekbox_store::seqmap::uid_of and peekbox_store::seqmap::seq_of

File: `spec/lean/Peekbox/Seqmap.lean`. Vector: `spec/vectors/bijection.json`.

- `uidOf_zero` — sequence 0 is none.
- `uidOf_of_range` — a sequence in `1..=len` reads `uids[seq - 1]`.
- `uidOf_oob` — a sequence past the end is none.
- `seqOf_get` — `seq_of` of `uid_of` returns that sequence when uids are unique.
- `uidOf_seqOf` — a present uid has a sequence.
- `seqOf_absent` — an absent uid is none.
- `seqmap_bijection` — on a strictly sorted snapshot the two maps invert each other.
- `bijection_vector` — uids `[1, 5, 9]`.

## peekbox_store wire uid

File: `spec/lean/Peekbox/Uid.lean`.

- `wireUid_eq_stored` — the wire uid equals the stored uid.
- `applyFlag_keeps_uid` — a flag change keeps the uid.
- `served_uid_is_stored` — the served uid equals the stored uid.
- `covers_10_11` — uidnext 12 covers uids 10 and 11.
- `covers_rejects_equal` — uidnext 10 rejects uid 10.
- `covers_iff` — covers is true when every uid is below uidnext.
- `same_input_same_uid` — the same stored uid gives the same wire uid.

## peekbox_imap::seqset::parse_set, resolve_sequence, and resolve_uids

File: `spec/lean/Peekbox/Seqset.lean`. Sort support: `spec/lean/Peekbox/Sort.lean`. Vector: `spec/vectors/seqset.json`.

- `clipRange_bounds` — a clipped number stays in `1..=count`.
- `clipRange_zero` — count 0 clips to empty.
- `expandSeq_bounds` — an expanded sequence stays in `1..=count`.
- `expandSeq_zero` — count 0 expands to empty.
- `flatMap_expand_zero` — every range expands to empty when count is 0.
- `resolveSequence_count_zero` — star does not invent a message.
- `resolveSequence_strict` — the sequence result is strictly sorted.
- `resolveSequence_in_mailbox` — every sequence result is in `1..=count`.
- `resolveSequence_star` — star is `N` when `N >= 1`.
- `clipLo_comm`, `clipHi_comm`, `clipRange_comm` — a reversed range swaps.
- `resolveSequence_swap` — `a:b` and `b:a` resolve to the same sequences.
- `expandUids_mem` — an expanded uid is in the snapshot.
- `resolveUids_subset` — every uid result is in the snapshot.
- `resolveUids_strict` — the uid result is strictly sorted.
- `expandUids_nil` — one range on an empty uid list is empty.
- `resolveUids_empty` — an empty uid list resolves to empty.
- `resolveUids_absent` — a missing uid is left out.
- `parseSet_empty` — the empty text is an error.
- `parseBound_zero` — a leading zero is an error.
- `parseDigits_exceeds` — one more digit past 4294967295 stops the parse.
- `parseSet_above_u32Max` — the number 4294967296 is a parse error.
- `seqset_vector` — the examples in `docs/PURE.md`.
- `mem_insert`, `insert_pairwise`, `sortUnique_pairwise`, `mem_sortUnique` — insertion sort used by both resolve functions.

## peekbox_imap::section::slice_partial

File: `spec/lean/Peekbox/Section.lean`. Vector: `spec/vectors/slice.json`.

- `slicePartial_infix` — the slice is an infix of the body.
- `slicePartial_length_le` — the slice is no longer than the body.
- `slicePartial_past_end` — a start at or past the end is empty.
- `slicePartial_count_zero` — count 0 is empty.
- `slice_vector` — body `abcdef`.

## peekbox_store::merge::merge

File: `spec/lean/Peekbox/Merge.lean`. Vector: `spec/vectors/merge.json`.

- `applyOne_uidvalidity` — one step keeps `uidvalidity`.
- `applyOne_uidnext` — one step does not shrink `uidnext`.
- `applyOne_length` — one step does not drop an entry.
- `applyOne_keeps` — an old id keeps uid, blob, and size.
- `merge_monotonic` — a full merge does not shrink entries, `uidnext`, or change `uidvalidity`. An old id keeps uid, blob, and size.
- `applyOne_flags` — an old id takes the new flags and the new internaldate.
- `applyOne_new` — a new id takes `uidnext`, then `uidnext` grows by 1.
- `merge_new` — the same new-id rule for one checked row.
- `merge_rejects_empty` — an empty `jmap_id` is an error.
- `merge_rejects_bad_blob` — a blob that is not 64 lowercase hex characters is an error.
- `merge_rejects_bad_date` — a bad internaldate is an error.
- `merge_rejects_bad_flag` — a bad flag is an error.
- `validFlag_recent` — the flag `\Recent` is not valid.
- `merge_rejects_recent` — a row that carries `\Recent` is a bad-flag error.
- `merge_vector` — ids `A` and `B` from `docs/PURE.md`.

## peekbox_imap::reject::is_write

File: `spec/lean/Peekbox/Reject.lean`. Vector: `spec/vectors/reject.json`.

- `dropWhile_no_space`, `takeWhile_no_space`, `dropWhile_not_space_nil` — a token has no space.
- `tokensGo_empty` — no fuel or no text gives no tokens.
- `tokens_atom` — one atom stays one atom.
- `takeWhile_append_space`, `dropWhile_append_space`, `dropWhile_one_space` — one space splits two atoms.
- `tokens_two` — two atoms split on one space.
- `fold_not_uid` — a write atom is not `UID`.
- `isWrite_of_atom` — a write atom is true.
- `fold_uid` — `UID` folds to `uid`.
- `isWrite_uid` — `UID` plus a write atom is true.
- `isWrite_other` — any other single atom is false.
- `isWrite_uid_other` — `UID` plus a non-write atom is false.
- `every_write_atom` — each listed write atom is true.
- `every_uid_write` — `UID` plus each listed write atom is true.
- `isWrite_trim_append` — spaces around `APPEND` stay true.
- `reject_vector` — the true and false commands in `docs/PURE.md`.

## peekbox_store::prune::select_prune

File: `spec/lean/Peekbox/Prune.lean`. Vector: `spec/vectors/prune.json`.

- `selectPrune_seq_lt` — every selected `seq` is strictly less than `retained_seq`.
- `selectPrune_not_ge` — a selected `seq` is not greater than or equal to `retained_seq`.
- `prune_ages` — age 200 and age 50.
- `prune_vector` — the five records in `docs/PURE.md`.

## peekbox_store::resume::sync_state

File: `spec/lean/Peekbox/Resume.lean`. Vector: `spec/vectors/resume.json`.

- `fold_choose` — the chosen record stays in the accumulator or the candidate list.
- `choose_mem` — the chosen record is a candidate.
- `chosen_mem` — a returned record is a candidate.
- `isCandidate_confirm_lt` — a confirm candidate has `parent < seq`.
- `isCandidate_confirm_parent` — a confirm candidate has its parent in the input.
- `parentPresent_mem` — a present parent is a record in the input.
- `mem_candidates_flag` — a candidate passes `isCandidate`.
- `syncState_confirm_parent_lt` — a returned confirm has `parent_seq` strictly less than `seq`.
- `syncState_confirm_parent_present` — a returned confirm has its parent in the input.
- `syncState_token_chosen` — a token is the state of the chosen record.
- `syncState_fork_not_token` — a fork is not a token.
- `syncState_shares_parent_fork` — a shared parent that is not one chain returns a fork.
- `syncState_shares_parent_not_token` — that shared parent is not turned into a token.
- `chain_returns_highest_token` — one confirm and one later snapshot return the highest token.
- `second_confirm_is_fork` — a second confirm on that parent is a fork.
- `second_snapshot_is_fork` — a second snapshot that has a child is a fork.
- `delta_with_child_is_fork` — a delta that has a child on that parent is a fork.
- `childless_snapshot_is_not_fork` — a snapshot with no child is not a fork.
- `childless_delta_is_not_fork` — a delta with no child is not a fork.
- `syncState_nil` — an empty input returns none.
- `resume_vector` — the sync-state examples in `docs/PURE.md`.
- `resume_confirm_only` — a lone confirm returns its token and has `parent < seq`.
