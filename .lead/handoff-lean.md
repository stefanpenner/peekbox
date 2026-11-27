# Lean handoff

Branch: `lean`.

Parent: `31cac2faea9beeadb512cb28f99963e67da6cd35`.

Proof commit: `05026866db07879f9e794c834fe65953e78c932c`.

Previous tip: `3a8df3aa4135cf72fe4e81d364f58cd343490cd7`.

Repair tip: `1f9f0ad187c5f939fcc9c7022068c6597589be13`.

`/Users/stef/.elan/bin/lake build` in `spec/lean` completed successfully. The log shows no warning.

The build has no `sorry`, no `admit`, and no project `axiom`.

`#print axioms` on every theorem gives this set:

- `propext`
- `Classical.choice`
- `Quot.sound`

`sorryAx` is absent. These three names are Lean prelude axioms. The project adds none.

The map from each theorem to the Rust name is `spec/ALIGNMENT.md`.

Theorem names:

- Seqmap: `uidOf_zero`, `uidOf_of_range`, `uidOf_oob`, `seqOf_get`, `uidOf_seqOf`, `seqOf_absent`, `seqmap_bijection`, `bijection_vector`
- Uid: `fnvOffset_value`, `fnvPrime_value`, `fnv1a_nil`, `fnv1a_cons`, `synthUid_eq_fnv`, `synthUid_deterministic`, `uint32OrAnd`, `synthUid_highBit`
- Seqset: `clipRange_bounds`, `clipRange_zero`, `expandSeq_bounds`, `expandSeq_zero`, `flatMap_expand_zero`, `resolveSequence_count_zero`, `resolveSequence_strict`, `resolveSequence_in_mailbox`, `resolveSequence_star`, `clipLo_comm`, `clipHi_comm`, `clipRange_comm`, `resolveSequence_swap`, `expandUids_mem`, `resolveUids_subset`, `resolveUids_strict`, `expandUids_nil`, `resolveUids_empty`, `resolveUids_absent`, `parseSet_empty`, `parseBound_zero`, `parseDigits_exceeds`, `parseSet_above_u32Max`, `seqset_vector`
- Sort: `mem_insert`, `insert_pairwise`, `sortUnique_pairwise`, `mem_sortUnique`
- Section: `slicePartial_infix`, `slicePartial_length_le`, `slicePartial_past_end`, `slicePartial_count_zero`, `slice_vector`
- Merge: `applyOne_uidvalidity`, `applyOne_uidnext`, `applyOne_length`, `applyOne_keeps`, `merge_monotonic`, `applyOne_flags`, `applyOne_new`, `merge_new`, `merge_rejects_empty`, `merge_rejects_bad_blob`, `merge_rejects_bad_date`, `merge_rejects_bad_flag`, `validFlag_recent`, `merge_rejects_recent`, `merge_vector`
- Reject: `dropWhile_no_space`, `takeWhile_no_space`, `dropWhile_not_space_nil`, `tokensGo_empty`, `tokens_atom`, `takeWhile_append_space`, `dropWhile_append_space`, `dropWhile_one_space`, `tokens_two`, `fold_not_uid`, `isWrite_of_atom`, `fold_uid`, `isWrite_uid`, `isWrite_other`, `isWrite_uid_other`, `every_write_atom`, `every_uid_write`, `isWrite_trim_append`, `reject_vector`
- Prune: `selectPrune_seq_lt`, `selectPrune_not_ge`, `prune_ages`, `prune_vector`
- Resume: `fold_choose`, `choose_mem`, `chosen_mem`, `isCandidate_confirm_lt`, `isCandidate_confirm_parent`, `parentPresent_mem`, `mem_candidates_flag`, `syncState_confirm_parent_lt`, `syncState_confirm_parent_present`, `syncState_token_chosen`, `syncState_fork_not_token`, `syncState_shares_parent_fork`, `syncState_shares_parent_not_token`, `syncState_nil`, `resume_vector`, `resume_confirm_only`

Vectors: `spec/vectors/bijection.json`, `seqset.json`, `slice.json`, `merge.json`, `reject.json`, `prune.json`, `resume.json`.

Sync state: a returned confirm has `parent_seq < seq`. A fork is not a token.

`parseSet_above_u32Max` says 4294967296 is a parse error. `merge_rejects_recent` says `\Recent` is a bad flag.

Not pushed. Not merged.
