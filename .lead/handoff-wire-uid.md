# wire-uid handoff

Branch: wire-uid-e2e
Base: 351f98e4825d592bd90f37d3a6d82aee9ac3b47c
Code tip: b54b2c750462a2f6ca481fadd694079f9237e1ac
This note is the next commit. It does not change the code.

The wire uid is the uid stored on the entry.
The oldest key that holds a jmap id claims that uid.
A later confirmed manifest can change the flags and the internal date. It keeps the uid.
The sequence number is the rank of the uid. The lowest uid is sequence 1.
UIDNEXT is the uidnext on the visible manifest.
The visible manifest is the complete manifest with the highest seq. The same seq uses the lowest key.
UIDNEXT is greater than every uid in that mailbox. A lower value is invalid.
UIDVALIDITY is the uidvalidity on that same manifest.
Two readers of the same manifest return the same uid.

Test in crates/peekbox-store/src/view.rs:

- view::tests::stored_uids_stay_and_uidnext_stays_on_the_manifest

A manifest uid 10 and a later uid 11 stay 10 and 11.
UIDNEXT stays 12 when the manifest says 12.

The fork read test in crates/peekbox/src/store.rs uses uidnext 3.
The mailbox holds stored uids 1 and 2. The confirm copies uidnext 3.
The fork count still increases.

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.

- rustcheck --clippy . passed in crates/peekbox-store.
- rustcheck --clippy . passed in crates/peekbox-imap.
- rustcheck --clippy . passed in crates/peekbox.
- lake build passed in spec/lean. The build has no sorry.

TLA invariant ServedIsStored checks that the served uid equals the stored uid.
ForkDetected and ChainStays stay in both configs.

## Prefix

- Status: pass
- Generated states: 3212819
- Distinct states: 797364
- Depth: 20
- Fingerprint collision estimate: 1.0E-7 optimistic, 2.6E-7 on the actual fingerprints
- Metadir: /tmp/tlc-wire-prefix2
- Finished in 01h 45min at 2026-11-29 19:38:57

## Reorder

Reorder TLC is still running.

- Pid: 53952
- Metadir: /tmp/tlc-wire-reorder2
- Config: spec/tla/Reorder.cfg
- Elapsed: 01h 59min at the handoff
