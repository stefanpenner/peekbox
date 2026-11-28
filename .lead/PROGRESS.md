ACK
ACK-2
ACK-3

# peekbox

Goal: a read-only IMAP server in Rust. Garage is the only source of truth. The S3 API is the only Garage API. Tag `v0.1.0` on `github.com/stefanpenner/peekbox` when C1 through C11 pass.

The contract is `docs/STORAGE.md` version 1. The pure functions are `docs/PURE.md`. The IMAP behavior is `docs/IMAP.md`. The same storage rules are in `~/src/jhoard/.lead/GARAGE-CONTRACT.md`.

Addendum 1 is in force. Garage has no conditional PUT. One pull process holds `flock` for one account. The pointer is a hint. The reader LISTs manifests and uses `visible_view`. A confirm manifest makes the data manifest visible before ack.

Addendum 2 is in force. The writer compacts a full snapshot and prunes old manifests. The server stays read-only. Blobs are never deleted.

Addendum 3 is in force. JMAP tokens live on the confirm manifest. A snapshot carries the same tokens. There is no `pull.json`.

jhoard addendum 2 picks the highest manifest number. Peekbox does not. Peekbox owns that choice.

## Checks

| Id | Check | Status | Evidence |
| --- | --- | --- | --- |
| C1 | Storage contract and `peekbox-store`, including snapshot compact and prune | PASS | Tip `dd4597b` on `master`. 42 tests passed. Review GO in `.lead/reviews/store-tip-3.md`. Real S3 is still C4. |
| C2 | IMAP server scope with tests first | PASS | Server tip `c0aae6c` on `master`. 13 tests passed. Review GO in `.lead/reviews/server-tip-2.md`. Command crate is `aacfd41`. |
| C3 | Prometheus metrics, including manifest count, last prune time, and pruned total | PASS | `/metrics` is in the server at `c0aae6c`. The scrape test finds the Garage series and the manifest series. |
| C4 | Unit, S3, transcript, client, crash tests | PASS | S3 round trip passed on `127.0.0.1:3920`. Crash tests `68ee465`. Smoke `f729e9a` checks CAPABILITY, LOGIN, LIST, SELECT, header FETCH, UID SEARCH, and IDLE over TLS. `curl imap://` did not run. |
| C5 | TLA+ TLC with Compact, Prune, and StateNeverAheadOfData | PASS | Tip `3dfcaeb` on `master`. Review GO in `.lead/reviews/tla-tip-2.md`. I ran TLC. Prefix: 3201832 generated, 792747 distinct, depth 20, queue 0. Reorder: 6173087 generated, 1158283 distinct, depth 20, queue 0. |
| C6 | Lean 4, no `sorry`, vectors tied to Rust, prune selector proof | PASS | Lean `a7a91c8` is GO. Rust loads all seven files in `spec/vectors`. Tip `865668b`. Review `.lead/reviews/vectors-tip.md` is GO. |
| C7 | cargo-fuzz, 30 min, no crash | PASS | Tip `3a1aa81`. command 2392073, section 0 crashes, literal 0 crashes, mime 2634922, manifest 15454534, auth 44935793. Each run was 1801 seconds. Review `.lead/reviews/fuzz-tip-3.md` is GO. |
| C8 | code-review GO, code-taste no fail, hostile-input | PASS | Grade leak, no fail mark. Envelope tip `c3bf3a0` is GO. Metrics tip `dde1808` is GO. Reviews: `final-tip.md`, `envelope-tip.md`, `metrics-read-tip.md`. |
| C9 | fmt, pedantic clippy, no unsafe | PASS | Tip `ab2f2b0`. Review `.lead/reviews/c9-tip.md` is GO. Grade has no fail mark. `session.rs`, `bytes.rs`, and `gate.rs` are gold. `command.rs` perf is ok. `rustcheck --clippy` and pedantic clippy passed. `missing_docs` denied check passed. |
| C10 | 50k mailbox bench in `.lead/BENCH.md` | PASS | Tip `f7dfd5d`. Fetch p50 3400.494 ms, p99 5343.339 ms. Search p50 3252.395 ms, p99 4603.459 ms. The clock starts after the mailbox load. |
| C11 | musl bins, Docker, CI, license, README | PASS | Tip `f7dfd5d`. Image `peekbox:pack-pin` is a static ARM aarch64 ELF. The CA bundle is in the image. `rustcheck --clippy` passed. Pedantic clippy passed. GitHub Actions has not run. |
| C12 | Prune safety: selector, no blob DELETE, server read-only, pin bound | PASS | `prune_never_deletes_a_blob_and_keeps_the_view`, `server_reader_has_no_delete_call`, and `standard_retention_is_longer_than_the_pin` passed on tip `dd4597b`. |
| C13 | Sync state on the confirm manifest, no `pull.json`, fork is not an overwrite | PASS | `crash_before_confirm_does_not_advance_state` and `a_second_confirm_with_the_same_parent_is_a_fork` passed. Null `jmap_state` on a delta is rejected. |

Test count: 121. Store 48. IMAP 26. Auth 27. Metrics 1. Server 19. Fuzz: six targets, 1801 seconds each after the fix. TLC: Prefix 792747 distinct. Reorder 1158283 distinct. Lean theorems: 103. Bugs found: 1 out-of-memory abort, fixed. Blockers: none.

## Task board

| Id | Author | Owns | Status |
| --- | --- | --- | --- |
| T1 | store `01a21dba-2eb9-7fc2-b45e-b33f861c1000` | `crates/peekbox-store/**` only | landed `dd4597b` |
| T2 | tla `01a21dba-2eb9-7fc2-b45e-b34c46055c6b` | `spec/tla/**` only | landed `3dfcaeb` |
| T3 | lean `01a21dba-2eb9-7fc2-b45e-b35e19f7a246` | `spec/lean/**`, `spec/vectors/**`, `spec/ALIGNMENT.md` | landed `a7a91c8` |
| T4 | imap `01a21f24-ebb9-79d0-b031-ccbd3384aa02` | `crates/peekbox-imap/**` | landed `aacfd41` |
| T5 | auth `01a21f24-ebb9-79d0-b031-cccd1404addb` | `crates/peekbox-auth/**` | landed `8a66007` |
| T6 | metrics `01a21f24-ebb9-79d0-b031-ccd1f12ad316` | `crates/peekbox-metrics/**` | landed `dbdfd78` |
| T7 | server `01a21f70-b30f-7b11-950a-afe813e9b845` | `crates/peekbox/**` | landed `c0aae6c` |
| T8 | fuzz `01a21fa3-c7fb-7a33-a826-271836ca7107` | `fuzz/**` | landed `cd4c7ff` |
| T10 | imap-oom `01a21fd2-260b-77a1-9a87-603e7f2f3833` | `crates/peekbox-imap/**`, `crates/peekbox/src/gate.rs` | landed `e5084a5` |
| T11 | envelope `01a22028-fdfb-78b2-b821-54ef58d2fcab` | `crates/peekbox-imap/**` | landed `c3bf3a0` |
| T12 | metrics-read `01a22028-fdfb-78b2-b821-54f98215bf72` | `crates/peekbox/src/store.rs`, store list time | landed `dde1808` |
| T13 | fuzz `01a21fa3-c7fb-7a33-a826-271836ca7107` | `fuzz/**` mime, manifest, auth | landed `3a1aa81` |
| T14 | vectors `01a2207c-a06b-75b3-8adc-b2a504068122` | `crates/peekbox-store/**`, `spec/vectors/resume.json` | landed `865668b` |
| T15 | s3live `01a22093-f49b-7ab2-a219-d978665f8d4f` | local Garage round trip | landed `68ee465` |
| T16 | imap-smoke `01a220a7-160b-7401-ad1c-0c14806f0086` | `crates/peekbox/tests/server.rs` | landed `f729e9a` |
| T17 | c9 `01a220f8-9659-7b50-ae7b-997e264fa58c` | session split, one literal rule, docs | landed `ab2f2b0` |
| T9 | pack `01a21fa3-c7fb-7a33-a826-2722651bc522` | Docker, CI, README, license, bench | landed `f7dfd5d` |

An author does not edit a file it does not own. An author does not edit this file. An author does not edit `docs/STORAGE.md`, `docs/PURE.md`, or `docs/IMAP.md`. A conflict with those files is a `BLOCKED` note.

## Wave

Wave 1 is T1, T2, and T3. They share no files. Worktrees: `~/.worktrees/peekbox/store`, `~/.worktrees/peekbox/tla`, `~/.worktrees/peekbox/lean`. Base commit is `6fc4927`. The authors were steered onto addendum 2. They did not start over.

Land is `git merge --ff-only` by a non-author. If master moves, the author rebases, then the lead lands.

## Messages

- ACK. The contract is written. Wave 1 starts.
- Addendum 1 is applied to `docs/STORAGE.md` and to the jhoard contract file. Conditional PUT is not a lock.
- Wave 1 is running. T1 store `01a21dba-2eb9-7fc2-b45e-b33f861c1000`. T2 tla `01a21dba-2eb9-7fc2-b45e-b34c46055c6b`. T3 lean `01a21dba-2eb9-7fc2-b45e-b35e19f7a246`.
- ACK-2. Addendum 2 is in the storage contract and in the jhoard contract file. C12 is added. T1, T2, and T3 are steered. They do not start over.
- ACK-3. JMAP tokens are on the confirm manifest. There is no `pull.json`. C13 is added. The jhoard contract file matches. T1, T2, and T3 are steered. They do not start over.
- T3 tip `a7a91c8` is GO. `lake build` completed 22 jobs. `git merge --ff-only lean` landed it on `master`. C6 stays FAIL until Rust loads the vectors. The store branch must rebase before its land.
- T1 tip `dd4597b` is GO. I ran 42 tests, fmt, and pedantic clippy. `git merge --ff-only store` landed it. C1, C12, and C13 are PASS. C4 stays FAIL because no real S3 endpoint ran. C6 stays FAIL because Rust does not load `spec/vectors`.
- T8 fuzz `01a21fa3-c7fb-7a33-a826-271836ca7107` and T9 pack `01a21fa3-c7fb-7a33-a826-2722651bc522` are running from `c0aae6c`.
- T9 handoff is tip `a2bb890`. Reviewer `01a21fbe-f67a-7a10-a48d-989e14f8ea2d` wrote `.lead/reviews/pack-tip.md`. Verdict NO-GO. Archive `.lead/archive/pack-a2bb890.md`. The same author repairs. C10 and C11 stay FAIL.
- T9 repair tip is `f7dfd5d`. Reviewer `01a21fbe-f67a-7a10-a48d-989e14f8ea2d` wrote `.lead/reviews/pack-tip-2.md`. Verdict GO. I ran `rustcheck --clippy` and pedantic clippy. The image binary is a static ARM aarch64 ELF. `git merge --ff-only` landed it. C10 and C11 are PASS. GitHub Actions has not run.
- T8 tip `11228e45` is NO-GO. Reviewer `01a21fd2-260b-77a1-9a87-602bb7bb66fa` wrote `.lead/reviews/fuzz-tip.md`. Archive `.lead/archive/fuzz-11228e45.md`. The tip stores 16074 generated corpus files. The same author removes them. C7 stays FAIL.
- T8 repair tip is `2c210ae` on `f7dfd5d`. 83 corpus files. No 40-hex name. The OOM artifact stays. Reviewer `01a21fd2-260b-77a1-9a87-602bb7bb66fa` wrote `.lead/reviews/fuzz-tip-2.md`. Verdict GO. rustfmt 1.98 failed on the import in `common.rs`. The format commit is `cd4c7ff`. `git merge --ff-only` landed it. C7 stays FAIL.
- T10 tip `fe964b2` is NO-GO. Reviewer `01a21fe4-69b1-7413-89e4-65ad69572809` wrote `.lead/reviews/imap-oom-tip.md`. Archive `.lead/archive/imap-oom-fe964b2.md`. A short padded non-sync header skips discard. The same author repairs `session.rs` and the same bug in `gate.rs`.
- T10 repair tip is `e5084a5` on `cd4c7ff`. Reviewer `01a21fe4-69b1-7413-89e4-65ad69572809` wrote `.lead/reviews/imap-oom-tip-2.md`. Verdict GO. I ran `rustcheck --clippy` and pedantic clippy in `peekbox-imap` and `peekbox`. `git merge --ff-only` landed it.
- Command fuzz re-run on `e5084a5` ended at 2026-11-28T03:02:00Z. The log says `Done 2392073 runs in 1801 second(s)` and `EXIT:0`. No new artifact. C7 stays FAIL. BODYSTRUCTURE, manifest decode, and SASL auth still need a 30 minute target.
- The same fuzz author is adding those three targets. Reviewer `01a2201c-b499-7941-89ba-66f09d7837ff` wrote `.lead/reviews/final-tip.md`. Verdict NO-GO. Archive `.lead/archive/final-e5084a5.md`. Grade leak. No fail mark.
- T11 tip `c3bf3a0` is GO. Review `.lead/reviews/envelope-tip.md`. `rustcheck --clippy` and pedantic clippy passed. `git merge --ff-only` landed it.
- T12 tip `dde1808` is GO. Review `.lead/reviews/metrics-read-tip.md`. I ran `rustcheck --clippy` and pedantic clippy in `peekbox-store` and `peekbox`. `git merge --ff-only` landed it. C8 is PASS. The grade is leak. There is no fail mark.
- T13 tip `3a1aa81` is GO. Review `.lead/reviews/fuzz-tip-3.md`. `rustfmt` 1.98 passed. `git merge --ff-only` landed it. C7 is PASS.
- T14 `01a2207c-a06b-75b3-8adc-b2a504068122` is loading bijection, merge, prune, and resume. C6 stays FAIL.
- The resume fork case had no tokens, so it was not a candidate. `sync_state` stays. The extra confirm in `resume.json` gets email `s3` and the other three tokens. The result stays fork.
- T14 tip `865668b` is GO. Review `.lead/reviews/vectors-tip.md`. `rustcheck --clippy` and pedantic clippy passed. `git merge --ff-only` landed it. C6 is PASS.
- T15 tip `68ee465` is GO. Review `.lead/reviews/s3-tip.md`. Pedantic clippy passed. `git merge --ff-only` landed it. The S3 round trip passed.
- T16 tip `f729e9a` is GO. Review `.lead/reviews/imap-smoke-tip-2.md`. The reply must contain `From: Ada <ada@example.com>`. `rustcheck --clippy` and pedantic clippy passed. `git merge --ff-only` landed it. C4 is PASS. `curl imap://` did not run.
- T17 tip `ab2f2b0` is GO. Review `.lead/reviews/c9-tip.md`. The grade has no fail mark. `rustcheck --clippy` and pedantic clippy passed. `git merge --ff-only` landed it. C9 is PASS. C1 through C13 are PASS.

DONE

## Final report

Repo: `https://github.com/stefanpenner/peekbox`. Tag `v0.1.0` is the commit that adds this report. The code tip under it is `ab2f2b0`.

The store is Garage over the S3 API. There is no K2V. A blob key is the SHA-256 of the raw message. A manifest is an immutable sequence file. The pointer is a hint. The reader lists manifests and keeps the union of every complete manifest. A confirm carries the JMAP tokens. A snapshot carries the same tokens. There is no `pull.json`. The writer holds one local lock per account. The only delete is an old manifest that is older than the retained snapshot, older than the retention window, and whose ids are on that snapshot. Blobs stay.

TLA+ invariants: TypeOK, NoIncomplete, ChainUid, UidValid, WireStable, MsgStable, ServerNoWrite, BlobsKept, ForkDetected, PruneSafe, PinOk, RetentionWindow, StateNeverAheadOfData. Prefix: 3201832 generated, 792747 distinct, depth 20. Reorder: 6173087 generated, 1158283 distinct, depth 20.

Lean has 103 theorems and no `sorry`. The contract theorems include `selectPrune_seq_lt`, `syncState_confirm_parent_lt`, `syncState_fork_not_token`, `parseSet_above_u32Max`, `merge_rejects_recent`, and `validFlag_recent`.

Tests: store 48, IMAP 26, auth 27, metrics 1, server 19. Total 121.

Fuzz, each 1801 seconds. Command re-run 2392073 runs and 0 crashes. Section 14953906 runs and 0 crashes. Literal 2857901 runs and 0 crashes. MIME 2634922 runs and 0 crashes. Manifest 15454534 runs and 0 crashes. Auth 44935793 runs and 0 crashes. The first command run found one out-of-memory abort on `{05+}`. The fix landed. The artifact stays.

Code review closed the envelope panic, the missing fork metric, the weak header FETCH check, the generated fuzz corpus, the unpinned image, and the padded literal special case. The taste grade on the final split has no fail mark. `session.rs`, `bytes.rs`, and `gate.rs` are gold. `command.rs` perf is ok because a FLAGS fetch still loads every blob. `serve.rs` still waits on one thread per store read. Those two leaks were not part of this split.

The release binary is a Mach-O arm64 file of 10381808 bytes. The earlier static musl image is not on this machine now. The 50000 message bench on this Mac, after the mailbox load, is fetch p50 3400.494 ms and p99 5343.339 ms. Search p50 is 3252.395 ms and p99 is 4603.459 ms.

Not done: `curl imap://` did not run. GitHub Actions has not run yet. A FLAGS fetch still loads every blob. One store read still blocks the socket thread.

Deployment, not applied. Peekbox is not installed on the NAS or on ser9. Garage on the NAS is unchanged. The server needs a bucket, a read-only key, region `garage`, path-style access, a TLS certificate, and the auth secret file. The writer key stays off this server. Port 993 stays off the WAN. ser9 opens only 80 and 443, so 993 on ser9 needs a node firewall change. The NAS can publish 993 without that change. devlayer PR #94 stays the draft `mail-backup` branch. It still plans Dovecot and Maildir. This tag does not edit that PR.
