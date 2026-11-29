# spec-chain handoff

Branch: spec-chain
Base: 037b2ff60ffd308d3673229b02245695451595b2
Spec commit: 55097a00e8358a1e8c17e146179862a82bc1f77a
This note is the next commit. It does not change the spec.

One confirm and one later snapshot may share a parent.
That pair is one chain.
Resume returns the highest token.
The view fork stays false.
A snapshot with no child is not a fork.
A delta with no child is not a fork.
A delta that has a child on that parent is a fork.
A second snapshot that has a child is a fork.
A second confirm is a fork.
A real sibling stays a fork.

A lost blob PUT succeeds only when GET returns the same bytes.
The same size with different bytes is a conflict.

Files:

- docs/STORAGE.md
- docs/PURE.md
- spec/ALIGNMENT.md
- spec/tla/PeekboxStore.tla
- spec/tla/Prefix.cfg
- spec/tla/Reorder.cfg
- spec/lean/Peekbox/Resume.lean

## TLC

Prefix passed on the spec before the last ChainStays edit.
That earlier check also required an omitting snapshot to keep fork false.
The final check lets that snapshot stay a fork.
The fork predicates did not change after the Prefix run.
Reorder passed on the final spec.

Prefix:

- Status: pass
- Generated states: 3201832
- Distinct states: 792747
- Depth: 20
- Fingerprint collision estimate: 1.0E-7 optimistic, 3.2E-8 on the actual fingerprints

Reorder:

- Status: pass
- Generated states: 6173087
- Distinct states: 1158283
- Depth: 20
- Fingerprint collision estimate: 3.1E-7 optimistic, 3.2E-8 on the actual fingerprints

No invariant failed on the finished runs.

## Lean

`lake build` in `spec/lean` passed.
The proof has no `sorry`.
Each new theorem depends only on `propext`.

- `chain_returns_highest_token`
- `second_confirm_is_fork`
- `second_snapshot_is_fork`
- `delta_with_child_is_fork`
- `childless_snapshot_is_not_fork`
- `childless_delta_is_not_fork`

This branch is not pushed.
