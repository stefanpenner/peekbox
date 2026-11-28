tip: 3dfcaebbaf9a014317cc4db346f371a095f96f96
verdict: GO

Prefix: 3201832 generated, 792747 distinct, depth 20, queue empty, exit 0.
Reorder: 6173087 generated, 1158283 distinct, depth 20, queue empty, exit 0.
No invariant failed on either graph.

WireStable: closed. A copy that emits the stored uid violates WireStable. TLC reports the violation after RevealBlob. The stored uid is 1. The synth uid is 3. 64 states generated. Exit 1.
PruneSafe: closed. A copy that drops the snapshot-message conjunct violates PruneSafe. TLC reports the violation on Prune. Writer 1 has stored uid 1 and cov1D is false. The retained snapshot has no message 1. Age and seq still hold. 107575 states generated. Depth 11. Exit 1.

The checks were copies under /tmp. The tla worktree was not edited.
