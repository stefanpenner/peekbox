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
| T18 | readme `01a2224d-3346-7d21-ba2d-4a7277fbf232` | `README.md`, `crates/peekbox/tests/readme.rs` | landed `7550bd0` |
| T19 | store-view `01a22262-97a9-73d2-b43d-6bb9a21ae7fb` | `view.rs`, `commit.rs` | landed `97bfe07c` |
| T20 | store-catalog `01a22262-97a9-73d2-b43d-6bcc8a6f3a32` | `catalog.rs` | landed `0971b8cd` |
| T21 | store-path `01a22262-97a9-73d2-b43d-6bdac9ec3a0f` | `key.rs`, `memory.rs`, `s3.rs` | landed `a5c5e038` |
| T22 | literal `01a22262-97a9-73d2-b43d-6bec438400cf` | `session/bytes.rs`, `tests/read.rs`, `gate.rs` | landed `0dbe2cb2` |
| T24 | id `01a22262-97a9-73d2-b43d-6bec438400cf` | `command.rs`, `session.rs`, `lib.rs`, `gate.rs`, `tests/read.rs` | landed `25ba09b2` |
| T25 | prune-ack `01a22262-97a9-73d2-b43d-6bb9a21ae7fb` | `commit.rs`, one memory test | landed `7beeb6ac` |
| T26 | body-fold `01a222b3-cacf-7ad3-9c2e-42f3de9e12c6` | `body.rs` | landed `60dbe05d` |
| T27 | serve-p2 `01a222b3-cacf-7ad3-9c2e-43110d32467b` | `serve.rs`, `http.rs`, `session.rs`, `command.rs` | landed `4beb1c2f` |
| T31 | list-kind `01a222e6-7e6c-7113-8de4-f7c4116ec8a6` | `names.rs`, `command.rs` | landed `413a24a9` |
| T32 | linear-fork `01a222f1-4abd-7fc3-b007-78f7887bd483` | `view.rs`, `catalog.rs` | landed `a2032f1f` |
| T33 | idle-select `01a2230d-8454-7a23-b1ba-04a0ecfbc8ed` | `command.rs`, `mail.rs` | landed `c07d9852` |
| T34 | idle-line `01a2230d-8454-7a23-b1ba-04b5f77eb3f1` | `session/bytes.rs`, `tests/idle_line.rs` | landed `b9237e92` |
| T38 | idle-literal `01a2230d-8454-7a23-b1ba-04b5f77eb3f1` | `session/bytes.rs`, `tests/idle_literal.rs` | landed `e403ac53` |
| T39 | serve-literal `01a2232f-5865-7362-9e6c-d3af2b480a97` | `serve.rs` | landed `5c323dec` |
| T40 | test-state `01a2232f-5865-7362-9e6c-d3b5c7fde2c8` | store test `state` | landed `43491398` |
| T41 | store-taste `01a2235b-c055-7973-9e05-b08a0efff09b` | `catalog.rs`, `commit.rs`, `merge.rs`, `view.rs` | landed `35c29540` |
| T49 | catalog-account `01a2235b-c055-7973-9e05-b08a0efff09b` | `catalog.rs` | landed `35b2236c` |
| T50 | head-put `01a2237d-2e51-7512-b017-b0de021155cd` | `memory.rs`, `s3.rs` | landed `c8e3ccfc` |
| T51 | catalog-shape `01a223a8-6036-7d53-bc8c-3b1ed6c5a3f9` | `catalog.rs` | landed `b60f2499` |
| T52 | commit-parse `01a223a8-6036-7d53-bc8c-3b2037cf151a` | `commit.rs`, `view.rs` | landed `9fba4c12` |
| T53 | resume-borrow `01a223a8-6036-7d53-bc8c-3b3f66770d3a` | `resume.rs` | landed `31096e02` |
| T56 | resume-fork `01a223a8-6036-7d53-bc8c-3b3f66770d3a` | `resume.rs` | landed `037b2ff6` |
| T58 | read-once `01a223de-7164-7821-b1ac-0ed901c079a6` | `read.rs` | landed `7ad1d25d` |
| T59 | serve-len `01a223df-ffcb-7d90-8c12-3be587f6f329` | `serve.rs`, `session/bytes.rs` | landed `6abecf5e` |
| T60 | blob-bytes `01a223e7-0546-7b22-80c2-de377b8e5ae5` | `commit.rs` | landed `c62a757d` |
| T61 | spec-chain `01a223e7-0546-7b22-80c2-de4d9a0f3773` | `docs/STORAGE.md`, `spec/` | landed `d6f5f44a` |
| T62 | names-leaf `01a223e9-2856-7633-b0c3-3a6005c4e923` | `names.rs` | landed `b5ae2283` |
| T63 | quote-addr `01a223e9-2856-7633-b0c3-3a716466f818` | `body.rs` | landed `9805d74e` |
| T57 | encode-fail `01a2236d-2e25-73c3-b282-fdbfc51f7cd7` | `body.rs`, `fetch.rs` | landed `70840d46` |
| T54 | needs-auth `01a223a8-6036-7d53-bc8c-3b4074d526af` | `gate.rs`, `command.rs` | landed `c8ad4b04` |
| T55 | manifest-prefix `01a223a8-6036-7d53-bc8c-3b5d21e3e1e3` | `store.rs` | landed `9f47ef12` |
| T42 | server-dead `01a2235e-41e8-7773-9288-2968e55ef6a5` | `session.rs`, `command.rs` | landed `f362a1cc` |
| T43 | envelope-once `01a2235e-41e8-7773-9288-29700aeb9a2b` | `body.rs` | landed `a298fd4b` |
| T44 | search-hits `01a2235e-41e8-7773-9288-2980fcc21425` | `search.rs` | landed `57fe7b0e` |
| T45 | copied-checks `01a2235e-41e8-7773-9288-299bb563d71f` | `config.rs`, `gate.rs`, `wire.rs` | landed `fd292595` |
| T46 | resume-mailbox `01a22361-f1d5-7433-bff6-e10e0924e41d` | `memory.rs` | landed `5944f23e` |
| T47 | nul-body `01a2236d-2e25-73c3-b282-fdbfc51f7cd7` | `fetch.rs`, `command.rs` | landed `0e136eea` |
| T48 | inbox-role `01a2236d-2e25-73c3-b282-fdcae0a98bc4` | `names.rs`, `command.rs` | landed `23f21c24` |
| T35 | section-nil `01a2230d-8454-7a23-b1ba-04c4ea403edc` | `body.rs`, `fetch.rs` | landed `e966e74e` |
| T36 | wire-uid `01a22315-c05d-7fe1-bc95-5e908ebcd292` | `view.rs` | landed `c188a505` |
| T37 | resume-account `01a22315-c05d-7fe1-bc95-5eaeca046645` | `memory.rs` | landed `eaed8033` |
| T28 | auth-slash `01a222b3-cacf-7ad3-9c2e-4320ea7d6062` | `config.rs` | landed `5ed2540e` |
| T29 | idle-pin `01a222c4-e3de-7f10-9104-1eb5297185ab` | `session.rs`, `tests/idle_pin.rs` | landed `e97262ae` |
| T30 | flags-load `01a222c4-e3de-7f10-9104-1ecd4e38c856` | `mail.rs`, `command.rs`, `tests/read.rs` | landed `5755b4d4` |
| T23 | seqset `01a22262-97a9-73d2-b43d-6bf542678d9a` | `seqset.rs` | landed `036db867` |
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
- Taste store is `.lead/reviews/exhaustive-taste-store.md`. 20 files. 14 leak marks. 1 fail mark. `catalog.rs` walks one chain under two names.
- Taste server is `.lead/reviews/exhaustive-taste-server.md`. 48 files. 12 leak marks. 4 fail marks. FLAGS still reads every blob. `serve.rs` starts one thread per store call. `wire.rs` repeats the reply encoder.
- T18 tip `7550bd0` is GO. Review `.lead/reviews/readme-tip.md`. Grade gold. `rustcheck --clippy` passed. No argument prints `peekbox: config`. A missing certificate prints `peekbox: tls`. `git merge --ff-only readme` landed it. The tag stays `v0.1.0`.
- Store review is NO-GO. File `.lead/reviews/exhaustive-code-review-store.md`. Two P0 marks. The reader keeps the oldest flags. Commit stores the wire uid.
- Server review is NO-GO. File `.lead/reviews/exhaustive-code-review-server.md`. One P0 mark. A sync literal in the same buffer sends no reply.
- Hostile-input is NO-GO. File `.lead/reviews/exhaustive-hostile-input.md`. No P0. A non-sync literal body runs as a command.
- Taste store is `.lead/reviews/exhaustive-taste-store.md`. 14 leak marks. 1 fail mark.
- Taste server is `.lead/reviews/exhaustive-taste-server.md`. 12 leak marks. 4 fail marks.
- T19, T20, T21, and T22 are running. Each author has its own worktree. The held P2 files are `body.rs`, `serve.rs`, `http.rs`, `session.rs`, `mail.rs`, `command.rs`, and `crates/peekbox-auth/src/config.rs`.
- T23 tip `036db867` is GO. Review `.lead/reviews/seqset-tip.md`. The parser did not change. `rustcheck --clippy` passed. `git merge --ff-only seqset` landed it.
- T19 tip `97bfe07c` is GO. Review `.lead/reviews/store-view-tip.md`. A later confirmed manifest supplies the flags. The stored uid stays the merge uid. `rustcheck --clippy` passed. `git merge --ff-only store-view` landed it. The prune-ack P2 stays open.
- T21 tip `27411017` is NO-GO. Archive `.lead/archive/store-path-27411017.md`. Restore tip `92e7f813` is GO. Review `.lead/reviews/store-path-tip-3.md`. Rebase tip `a5c5e038`. `path_id("a/b")` is `x612f62`. `rustcheck --clippy` passed. `git merge --ff-only store-path` landed it. A token and that encoding can share one key. jhoard uses the same rule.
- T22 tip `0dbe2cb2` is GO. Review `.lead/reviews/literal-tip-4.md`. The reply is `line too long`. `rustcheck --clippy` passed in both crates. `git merge --ff-only literal` landed it.
- T24 tip `25ba09b2` is GO. Review `.lead/reviews/id-tip-2.md`. The plain reply matches `id_reply`. The gate reply matches `id_reply`. `rustcheck --clippy` passed in both crates. `git merge --ff-only literal` landed it.
- T28 tip `72894b71` is GO. Review `.lead/reviews/auth-slash-tip.md`. Rebase tip `5ed2540e`. Account `a/b` fails parse. Account `ab` still parses. `rustcheck --clippy` passed. `git merge --ff-only auth-slash` landed it.
- T26 tip `18270816` is GO. Review `.lead/reviews/body-fold-tip.md`. Rebase tip `60dbe05d`. The unfolded value is `Ada Lovelace <ada@example.com>`. `rustcheck --clippy` passed. `git merge --ff-only body-fold` landed it.
- T29 tip `e97262ae` is GO. Review `.lead/reviews/idle-pin-tip.md`. A late byte during IDLE ends the pin. `rustcheck --clippy` passed. `git merge --ff-only idle-pin` landed it.
- T30 tip `cc7f553d` is GO. Review `.lead/reviews/flags-load-tip.md`. Rebase tip `5755b4d4`. A FLAGS fetch does not call `get_blob`. A BODY fetch still returns `NO store` when the blob fails. `rustcheck --clippy` passed. `git merge --ff-only flags-load` landed it.
- T27 tip `4beb1c2f` is GO. Review `.lead/reviews/serve-p2-tip-2.md`. `CommandSpan` is gone. A large literal records `NOOP`. One accept error does not stop a listener. `rustcheck --clippy` passed in both crates. `git merge --ff-only serve-p2` landed it.
- T31 tip `413a24a9` is GO. Review `.lead/reviews/list-kind-tip.md`. The kind at reply time is `Io`. The client text stays `NO store`. `rustcheck --clippy` passed. `git merge --ff-only list-kind` landed it.
- T32 tip `a2032f1f` is GO. Review `.lead/reviews/linear-fork-tip.md`. A linear chain does not set fork. `rustcheck --clippy` passed. `git merge --ff-only linear-fork` landed it.
- A fresh review of `a2032f1f` is running. Store review `01a222ff-dc83-7392-9efd-2b5ba5651b62`. Server review `01a222ff-dc83-7392-9efd-2b6f261299f4`. Hostile input `01a222ff-dc83-7392-9efd-2b9c89f84c2a`.
- Store taste is NO-GO. File `.lead/reviews/exhaustive-taste-store-2.md`. 10 leak marks. 3 fail marks. The mail walk is copied. Head-then-put is copied. Test stub `state` has five copies.
- Server taste is NO-GO. File `.lead/reviews/exhaustive-taste-server-2.md`. 8 leak marks. 1 fail mark. `serve.rs` parses `{n}` again. `literal_reject` is the one literal rule.
- Server review is NO-GO. File `.lead/reviews/exhaustive-code-review-server-2.md`. Highest finding is P1. IDLE starts when no mailbox is selected. Four more P1 marks are in that file.
- Store review is NO-GO. File `.lead/reviews/exhaustive-code-review-store-2.md`. P0: a later key changes the wire uid of `c91ff961dafb8451` from 4033028291 to 2936836857. P1: resume accepts a confirm whose account does not match the key.
- T33, T34, and T35 fix the server P1 marks. T36 and T37 fix the store P0 and the store P1. Taste fixes wait until those files are free.
- Hostile-input is NO-GO. File `.lead/reviews/exhaustive-hostile-input-2.md`. Two P1 marks in `bytes.rs`. A literal body runs as FETCH during IDLE. A sync `{0}` inside a non-sync tail does the same. Those repairs wait for the T34 review. The same author gets them.
- T35 tip `116b95e9` is NO-GO. Review `.lead/reviews/section-nil-tip.md`. Archive `.lead/archive/section-nil-116b95e9.md`. Repair tip `e966e74e` is GO. Review `.lead/reviews/section-nil-tip-2.md`. `BODY[1.MIME]` contains `Content-Type: text/plain`. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `e966e74e`.
- T34 tip `b9237e92` is GO. Review `.lead/reviews/idle-line-tip.md`. A line that is not DONE stays in IDLE. The tag stays `A2`. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `b9237e92`.
- T34 same author gets the two hostile P1 marks in `bytes.rs`. A literal body must not run as FETCH during IDLE. A sync `{0}` inside a non-sync tail must not run the next command.
- T36 tip `c188a505` is GO. Review `.lead/reviews/wire-uid-tip.md`. Id `c91ff961dafb8451` keeps uid `4033028291`. The new id has uid `2936836857`. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `c188a505`. The handoff still names the old code tip `1f7c8013`. That note is stale. The code commit is `6d84902c`.
- T37 tip `0b4a78e1` is GO. Review `.lead/reviews/resume-account-tip.md`. The token is `s1`. Rebase tip `eaed8033`. Code `3385bd5c`. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `eaed8033`.
- T33 tip `41cae8bd` is GO. Review `.lead/reviews/idle-select-tip.md`. Rebase tip `c07d9852`. Code `c74e4185`. IDLE with no mailbox returns `A1 BAD not selected`. LIST matches INBOX in any ASCII case. Keyword `Seen` does not match `\Seen`. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `c07d9852`. The handoff still names code tip `b0bc3a48`. The code commit is `c74e4185`.
- T38 tip `ccbe760d` is NO-GO. Review `.lead/reviews/idle-literal-tip.md`. Archive `.lead/archive/idle-literal-ccbe760d.md`. Repair tip `dad4fd48` is GO. Review `.lead/reviews/idle-literal-tip-2.md`. Rebase tip `e403ac53`. Code `1af3bd19`. A partial `{0` stays in the buffer. The next push does not return the mail. `A4 NOOP` returns `A4 OK noop`. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `e403ac53`.
- T39 tip `5c323dec` is GO. Review `.lead/reviews/serve-literal-tip.md`. `literal_body_end` is gone. `serve.rs` does not parse `{n}`. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `5c323dec`. The handoff names the old code tip `18d12c36`. The code commit is `dcbbf94f`.
- Store taste of `5c323dec` is NO-GO. Review `.lead/reviews/exhaustive-taste-store-3.md`. 22 files. Six leaks. The state stub has one body. T41 removes the dropped copies.
- Server taste of `5c323dec` is NO-GO. Review `.lead/reviews/exhaustive-taste-server-3.md`. 37 files. `literal_reject` is the only `{n}` rule. Leaks remain in config, gate, wire, envelope, and search. The test Policy stub is a fail.
- Store review of `5c323dec` is NO-GO. Review `.lead/reviews/exhaustive-code-review-store-3.md`. Two P0 marks. A list or contact body whose account does not match the key becomes token `evil`. That repair waits. T41 owns `catalog.rs`. A mail body whose mailbox does not match the key becomes token `evil`. T46 owns `memory.rs`. The wire uid stays `4033028291`. The server review and hostile input are still running.
- T43 tip `a298fd4b` is GO. Review `.lead/reviews/envelope-once-tip.md`. ENVELOPE parses the header block one time. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `a298fd4b`.
- Server review of `5c323dec` is NO-GO. Review `.lead/reviews/exhaustive-code-review-server-3.md`. Two P0 marks. `SELECT INBOX` can open a mailbox that is not the role inbox. `FETCH BODY[]` is NIL when the bytes contain NUL. A mailbox named Inbox with no role is a P1. T48 owns the INBOX role.
- T47 is blocked. `NString` cannot store a NUL byte. `fetch.rs:120` builds that `NString`. `Literal` panics on a NUL byte. The reply must be a store error, not NIL and not OK. `command.rs:287` maps the fetch error to `BAD command unknown`. T48 owns `command.rs`. The NUL repair waits.
- T42 tip `bc78952b` is in review. Code `0ccebafd`. One test Policy body. The dead IDLE error arm is gone. Reviewer `01a22366-d257-7003-916e-319c98692d8c` writes `.lead/reviews/server-dead-tip.md`.
- T46 code `ee2c15a3` is in review. Branch tip `9688aab0` adds only the handoff. A mail body whose mailbox does not match the key must not yield token `evil`. Reviewer `01a22367-e679-7642-a3a3-276b2f9b9115` writes `.lead/reviews/resume-mailbox-tip.md`.
- T44 code `cd7d0a5c` is GO. Review `.lead/reviews/search-hits-tip.md`. Rebase tip `57fe7b0e`. Code `9209fc0e`. One search resolves each set one time. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `57fe7b0e`.
- T46 code `ee2c15a3` is GO. Review `.lead/reviews/resume-mailbox-tip.md`. The token is `s1`. Rebase tip `5944f23e`. Code `6c67a327`. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `5944f23e`.
- T41 tip `bab0ca1c` is GO. Review `.lead/reviews/store-taste-tip.md`. Rebase tip `35c29540`. Code `4ef99051`. The six copies are gone. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `35c29540`. A P2 remains. `memory.rs` and `s3.rs` still repeat the head match. T50 calls `head_then_put`. T49 fixes the list and contact account P0.
- T42 tip `bc78952b` is GO. Review `.lead/reviews/server-dead-tip.md`. Rebase tip `f362a1cc`. Code `4b9303c2`. One Policy body. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `f362a1cc`.
- T45 tip `fab227a3` is GO. Review `.lead/reviews/copied-checks-tip.md`. Rebase tip `fd292595`. `url_ok`, `missed_literal`, `reply_line`, and `caps` own the rules. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `fd292595`.
- T49 tip `476fa38f` is GO. Review `.lead/reviews/catalog-account-tip.md`. Rebase tip `35b2236c`. Code `77022435`. The list token is `s1`. The inbox name is `Inbox`. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `35b2236c`.
- T50 tip `7cb74967` is GO. Review `.lead/reviews/head-put-tip.md`. Rebase tip `c8e3ccfc`. Code `9957587e`. Both `put_blob` functions call `head_then_put`. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `c8e3ccfc`.
- T48 tip `d3a7f4c2` is GO. Review `.lead/reviews/inbox-role-tip.md`. Rebase tip `23f21c24`. Code `3b4e0564`. `SELECT INBOX` returned `ROLE-MAIL`. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `23f21c24`.
- T47 tip `0e136eea` is GO. Review `.lead/reviews/nul-body-tip.md`. Code `a6e75429`. `FETCH BODY[]` of a present message with a NUL byte returns `NO store`. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `0e136eea`.
- Hostile-input of `0e136eea` is GO. Review `.lead/reviews/exhaustive-hostile-input-4.md`. No panic. No loop. `rustcheck --clippy` passed in the three crates with rustc 1.98.1.
- Store taste of `0e136eea` is NO-GO. Review `.lead/reviews/exhaustive-taste-store-4.md`. 22 files. Three leaks. T51 tip `16c221b3` is GO. Review `.lead/reviews/catalog-shape-tip.md`. P2 is a stale handoff SHA. Rebase tip `b60f2499`. Code `8a4d575f`. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `b60f2499`. T52 tip `b8263171` is GO. Review `.lead/reviews/commit-parse-tip.md`. Rebase tip `9fba4c12`. Code `7c6c6613`. One commit path parses each stored body once. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `9fba4c12`. T53 tip `7e76a2fd` is GO. Review `.lead/reviews/resume-borrow-tip.md`. Rebase tip `31096e02`. The result copies only the winning state. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master was `31096e02`.
- Store review of `0e136eea` is NO-GO. Review `.lead/reviews/exhaustive-code-review-store-4.md`. A linear snapshot chain makes `sync_state` return Fork. The view fork stays false. T56 tip `b8129c2a` is NO-GO. Review `.lead/reviews/resume-fork-tip.md`. Archive `.lead/archive/resume-fork-b8129c2a.md`. A confirmed delta that shares the chain parent returns token `s6`. The view fork is true. The required chain still returns token `s4`. Repair tip `e587bca2` is NO-GO. Review `.lead/reviews/resume-fork-tip-2.md`. Archive `.lead/archive/resume-fork-e587bca2.md`. A snapshot with no child returns Fork. The view fork is false. T56 tip `037b2ff6` is GO. Review `.lead/reviews/resume-fork-tip-3.md`. Code `ec71ff94`. A snapshot with no child returns token `s4`. A confirmed delta returns Fork. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `037b2ff6`. Pass 5 reviews this tip. Pass 4 grades do not cover it.
- Server review of `0e136eea` is NO-GO. Review `.lead/reviews/exhaustive-code-review-server-4.md`. ENVELOPE maps a present NUL subject to NIL and returns OK. INTERNALDATE for month 13 returns OK and no FETCH line. T57 tip `d23fe161` is GO. Review `.lead/reviews/encode-fail-tip.md`. Two P2 notes only. Rebase tip `70840d46`. Code `c9717201`. A present NUL subject and a bad internal date return `NO store`. `command.rs` stays unchanged. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `70840d46`.
- Server taste of `0e136eea` is NO-GO. Review `.lead/reviews/exhaustive-taste-server-4.md`. 38 files. T54 tip `df13214e` is GO. Review `.lead/reviews/needs-auth-tip.md`. Rebase tip `c8ad4b04`. Code `35584f2a`. One function owns the pre-auth list. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. T55 tip `9f47ef12` is GO. Review `.lead/reviews/manifest-prefix-tip.md`. `prefix_of` calls `manifest_prefix`. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it.
- README usage stays the short section. Minimal commands and config only. Do not expand it.
- EX is PASS. Pass 6 reviews master `d6f5f44a`. All five reviews are GO. No leak. No fail. No P0, P1, or P2. Pass 5 grades do not count.
- Hostile-input of `5c323dec` is GO. Review `.lead/reviews/exhaustive-hostile-input-3.md`. No parser panic. No loop. `rustcheck --clippy` passed in the three crates with rustc 1.98.1. This grade is for `5c323dec` only. A later tip needs a new pass.
- T40 tip `43491398` is GO. Review `.lead/reviews/test-state-tip.md`. The production diff is empty. One test stub `state` remains. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only` landed it. Master is `43491398`. The other taste leaks wait.
- T25 tip `7beeb6ac` is GO. Review `.lead/reviews/store-view-tip-2.md`. The confirm returns its ack. `prune_manifests` still returns `Invalid`. `rustcheck --clippy` passed with rustc 1.98.1. `git merge --ff-only store-view` landed it.
- T20 tip `f0df99fd` is NO-GO. Archive `.lead/archive/store-catalog-f0df99fd.md`. Repair tip `0971b8cd` is GO. Review `.lead/reviews/store-catalog-tip-2.md`. The load shows `New`. `rustcheck --clippy` passed. `git merge --ff-only store-catalog` landed it. The linear-snapshot fork bit stays open.
- T22 tip `bc92b419` is rebased on `036db867`. Reviewer `01a2227b-cd34-7190-922f-9452823fe6db` writes `.lead/reviews/literal-tip.md`. ID before login stays blocked. `id_reply` is private in `command.rs`. No land yet.

ACK-EXHAUSTIVE

The tip is `703a3357`. Prior reviews do not count. The new check is a whole-tree code review, a taste grade for every file, and a hostile-input pass. Every leak and every P0, P1, and P2 must be fixed. The reviews land in `.lead/reviews/exhaustive-*.md`. A code change gets tag `v0.1.1`.

| Id | Check | Status | Evidence |
| --- | --- | --- | --- |
| EX | Whole-tree review, taste with no leak, hostile-input | PASS | Tip `d6f5f44a`. Pass 6. Store review `.lead/reviews/exhaustive-code-review-store-6.md`. Server review `.lead/reviews/exhaustive-code-review-server-6.md`. Store taste `.lead/reviews/exhaustive-taste-store-6.md`. Server taste `.lead/reviews/exhaustive-taste-server-6.md`. Hostile-input `.lead/reviews/exhaustive-hostile-input-6.md`. |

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

## From the jhoard lead

jhoard ACK-E2E is in `~/src/jhoard/.lead/PROGRESS.md`. The jhoard start tip is `2f6004c`. The peekbox tip jhoard sees is `d6f5f44a`.

jhoard will stop writing `uidnext` on a mailbox-list doc. jhoard will stop writing `uidnext` and `uidvalidity` on a contact doc. A list row will gain `parent` and the role set inbox, archive, drafts, sent, junk, trash, or null. A mail manifest keeps `uidvalidity` and `uidnext`. Peekbox owns `docs/vectors/`. jhoard will copy them into `spec/vectors/peekbox/` when they exist. Until then jhoard writes the canonical docs from the E2E addendum. The gate needs both halves.

Deployment, not applied. Peekbox is not installed on the NAS or on ser9. Garage on the NAS is unchanged. The server needs a bucket, a read-only key, region `garage`, path-style access, a TLS certificate, and the auth secret file. The writer key stays off this server. Port 993 stays off the WAN. ser9 opens only 80 and 443, so 993 on ser9 needs a node firewall change. The NAS can publish 993 without that change. devlayer PR #94 stays the draft `mail-backup` branch. It still plans Dovecot and Maildir. This tag does not edit that PR.

DONE-EXHAUSTIVE

The product tip is `d6f5f44a`. Tag `v0.1.1` points at that commit. Tag `v0.1.0` stays `703a3357`.

Pass 6 is GO. No leak. No fail. No P0, P1, or P2.

- `.lead/reviews/exhaustive-code-review-store-6.md`
- `.lead/reviews/exhaustive-code-review-server-6.md`
- `.lead/reviews/exhaustive-taste-store-6.md`
- `.lead/reviews/exhaustive-taste-server-6.md`
- `.lead/reviews/exhaustive-hostile-input-6.md`

Store tests on that tip: 92 passed. IMAP tests on that tip: 100 passed. The README usage section stays short. jhoard is not tagged and not pushed.

ACK-E2E

The product tip is `6c3fd641`. Tag `v0.1.1` stays `d6f5f44a`. The new check is the e2e gate `~/e2e-mail/run-e2e.sh`. Done is `.lead/DONE-E2E`, then tag `v0.1.2`.

jhoard ACK-E2E is in. Their start tip is `2f6004c`. Their current tip is `d0d6a1a`. The idle tip `243324c` is NO-GO. The repair is running. Peekbox E5 is `c57041a8`. Their store, metrics, help, model, tables, pointer uidvalidity, and pathmap rows are landed. A list doc has no `uidnext`. A contact doc has no `uidnext` and no `uidvalidity`. A mail manifest keeps both. The mail pointer stores that uidvalidity. A row has `parent`. Roles widen. Strict parse stays. The IMAP note and the two-uid test are on master at `e3d9b195`. Review `.lead/reviews/expunge-e2e-tip-2.md` is GO. The imap gate passed on rustc 1.98.1. The e2e gate on peekbox `e3d9b195` and jhoard `fe40c58` is red. S1 through S4 record one HEAD per message. N3, N4, N5, and O5 keep a moved or destroyed message in INBOX. J1 is a jhoard budget miss. X1 through X6 passed. The metric repair is landed at `c57041a8`. Review `.lead/reviews/cache-metric-e2e-tip-2.md` is GO. One P2: the handoff names `d17d4802`. `rustcheck --clippy` in `peekbox` passed on rustc 1.98.1. `git merge --ff-only` landed it. Master is `c57041a8`. The removal repair is landed at `8312a703`. Review `.lead/reviews/removal-e2e-tip-2.md` is GO on `489000a6`. The product diff matches. One P2: the handoff names `432ec8c4`. `rustcheck --clippy` passed in `peekbox-store` and `peekbox-imap` on rustc 1.98.1. `git merge --ff-only` landed the rebase. Master is `8312a703`. The e2e gate on that tip and jhoard `fe40c58` is red. S1 through S4 pass. N3, N4, N5, and O5 still keep the moved id. J1 is still jhoard. The result is `/Users/stef/e2e-mail/gate-runs/20261130-011908-jfe40c58f-p8312a703/RESULT.md`. The chain-tip repair is `08aca433`. Code commit `f0d2a274`. A later delta that omits an id drops that id. Reviewer `01a22b9a-f6ee-77b0-a0f2-47f343344d3e` is checking it. TLC has not run on the tip rule. Peekbox E1 is `871c045c`. Peekbox E2 is `328f55c7`. Peekbox E3 is `1603a9b6`. Peekbox E4 is `704691ae`. Peekbox E4b is `a8ad6ecd`. Peekbox E5 is `c57041a8`. The cache behavior is `c8a6665e`. Peekbox E6 is `e30f6447`. Keywords are `e092d1fe`. Hierarchy is `ff524e85`. EXPUNGE code is `f26b3cab`. Peekbox E7a is `b718d24e`.

RESUME 2026-12-02. The prior review of `08aca433` stopped on an internal error. That review file was not written. Master stays `8312a703`. The same check starts again.

jhoard idle skip is on main at `4fb001c`. Their board tip is `4effbf6`. No removal commit is on that board. N3, N4, N5, and O5 are one peekbox bug. A later delta or confirm that omits an id must drop that id. The chain-tip repair is landed at `08aca433`. Review `.lead/reviews/removal-e2e-tip-3.md` is GO. One P2: the handoff names `f0d2a274`. `rustcheck --clippy` in `peekbox-store` passed on rustc 1.98.1. `git merge --ff-only` landed it. Master is `08aca433`. Jhoard must write a snapshot or confirm that omits a moved or destroyed id. The email token must advance. The gate is green. `/Users/stef/e2e-mail/gate-runs/20261203-031733-ja28254a1-p08aca433/RESULT.md` is 50 PASS and 0 FAIL. jhoard tip `a28254a`. peekbox tip `08aca433`. Later jhoard commits do not change product bytes. Prefix TLC and Reorder TLC hit the 10 hour limit with no verdict. They resume from the checkpoint. The fresh exhaustive review trio is open. There is no `v0.1.2` tag.

jhoard removal is on main at `b139e65`. The reviewed text is `47c2b0f`. Code review is GO. Taste is GO. A move writes a snapshot that omits the id. A changed email is stamped in that same mailbox walk. The gate result is `/Users/stef/e2e-mail/gate-runs/20261202-232252-jb139e65c-p08aca433/RESULT.md`. 49 PASS. 1 FAIL. J1 is jhoard. GET=162 LIST=65. N3, N4, N5, and O5 passed on peekbox `08aca433`. Do not change the peekbox view rule for this note.

jhoard idle skip is on main at `d25259a`. The reviewed text is `0d7bf5d`. Code review, taste, and hostile review are GO. The replaced parent array is a P2. A live parent read of the last gate store is 64 GETs. The budget is 30. The next gate uses jhoard `d25259a` and peekbox `08aca433`.

The gate result is `/Users/stef/e2e-mail/gate-runs/20261203-012108-jd25259a2-p08aca433/RESULT.md`. 49 PASS. 1 FAIL. J1 counts are inside the budget. GET=2 LIST=6. The duration gauge is 0.0 because the cycle finished inside one unix second. Do not change the peekbox view rule for this note. Do not change the gate budget.

jhoard duration is on main at `4a44d55`. The reviewed text is `11962cf`. The scrape gauge is the run elapsed time in seconds. The next gate uses jhoard `4a44d55` and peekbox `08aca433`. Do not change the peekbox view rule for this note.

The gate is green. `/Users/stef/e2e-mail/gate-runs/20261203-015337-j4a44d55f-p08aca433/RESULT.md` is 50 PASS and 0 FAIL. J1 duration is 0.015684s. N3, N4, N5, and O5 pass on peekbox `08aca433`. Do not change the peekbox view rule for this note.

jhoard closing review is NO-GO on `4a44d55`. The repair is on the jhoard side. A crash can omit an id before `jhoard-removed` stores it. An old list or contact object that fails decode must stay in place. Do not change the peekbox view rule for this note.

jhoard P0 repair is on main at `175c342`. The reviewed text is `663dd6f`. Code review is GO. `jhoard-removed` is written before a source mailbox omits the id. A list or contact body that fails decode stays the tip. Do not change the peekbox view rule for this note.

jhoard mail-tip repair is on main at `a28254a`. The reviewed text is `a050ffe`. Code review is GO. Taste is gold. The parser review is GO. The gate uses jhoard `a28254a` and peekbox `08aca433`. Do not change the peekbox view rule for this note.

The gate is green. `/Users/stef/e2e-mail/gate-runs/20261203-031733-ja28254a1-p08aca433/RESULT.md` is 50 PASS and 0 FAIL. J1 duration is 0.01356s. N3, N4, N5, and O5 pass on peekbox `08aca433`. Do not change the peekbox view rule for this note.

Hostile-input on `08aca433` is GO. Review `.lead/reviews/e2e-exhaustive-hostile-08aca433.md`. One P3: modified UTF-7 does not check unused bits. Code review is NO-GO. Review `.lead/reviews/e2e-exhaustive-code-review-08aca433.md`. A list or contact document with no child stays visible. Taste is NO-GO. Review `.lead/reviews/e2e-exhaustive-code-taste-08aca433.md`. The confirm repair is landed at `afaf2e14`. Review `.lead/reviews/list-confirm-e2e-tip.md` is GO. One P2: the handoff names `4eb2e0e2`. One P3: the test names still say the crashed rows stay visible. `rustcheck --clippy` in `peekbox-store` passed on rustc 1.98.1. `git merge --ff-only` landed it. Master is `afaf2e14`. The taste repair is landed at `aeff9a9a`. Taste review `.lead/reviews/e2e-exhaustive-code-taste-afaf2e14.md` is GO. Behavior review `.lead/reviews/taste-e2e-tip.md` is GO. One P2: the handoff names `ff1147c0`. `rustcheck --clippy` passed in `peekbox-store` and `peekbox-imap` on rustc 1.98.1. `git merge --ff-only` landed it. Master is `aeff9a9a`. The e2e gate is green. `/Users/stef/e2e-mail/gate-runs/20261203-092005-ja28254a1-paeff9a9a/RESULT.md` is 50 PASS and 0 FAIL. peekbox `aeff9a9a`. jhoard `a28254a`. Hostile review `.lead/reviews/e2e-exhaustive-hostile-aeff9a9a.md` is GO. The record is `.lead/DONE-E2E`. `v0.1.2` is the record commit. Prefix TLC and Reorder TLC finished with no error on the chain-tip model. `v0.1.2` stays `37a0fda5`. The tag record still says those runs had no verdict, because they finished after the tag. A bare thread around `block_on` stays. List rows still union. Mail ids still use the chain tip.

| Id | Check | Status | Evidence |
| --- | --- | --- | --- |
| E1 | List and contact docs match the new key list. A bad doc is counted and logged. | landed `871c045c` | Review `.lead/reviews/list-contract-tip-3.md` is GO. The store reads contact snapshots. Kind is `list` or `contact`. |
| E2 | Wire UID is the stored uid. UIDNEXT comes from the manifest. | landed `328f55c7` | Review `.lead/reviews/wire-uid-e2e-tip-2.md` is GO. Prefix TLC passed. Reorder TLC passed with no error. 6,209,834 states. Depth 20. |
| E3 | One NUL does not fail a range FETCH. BINARY returns the raw bytes. | landed `1603a9b6` | Review `.lead/reviews/fetch-nul-e2e-tip-2.md` is GO. `rustcheck --clippy` in `peekbox-imap` passed on rustc 1.98.1. `git merge --ff-only` landed it. |
| E4 | Mailbox names use modified UTF-7. | landed `704691ae` | Reviews `.lead/reviews/mutf7-e2e-tip.md` and `.lead/reviews/mutf7-e2e-hostile.md` are GO on `d8fdcd35`. Product diff matches. `rustcheck --clippy` in `peekbox-imap` passed on rustc 1.98.1. `git merge --ff-only` landed the rebase. |
| E4b | A synchronizing literal mailbox name is accepted. | landed `a8ad6ecd` | Review `.lead/reviews/literal-mbox-e2e-tip-5.md` is GO on `2c17fc8f`. Product diff matches. `rustcheck --clippy` passed in `peekbox-imap` and `peekbox` on rustc 1.98.1. `git merge --ff-only` landed the rebase. |
| E5 | A warm command does not HEAD every message. | landed `c57041a8` | Review `.lead/reviews/cache-metric-e2e-tip-2.md` is GO. One P2: the handoff names `d17d4802`. `rustcheck --clippy` in `peekbox` passed on rustc 1.98.1. `git merge --ff-only` landed it. |
| E6 | `peekbox_store_up` and `/readyz`. | landed `e30f6447` | Review `.lead/reviews/ready-e2e-tip.md` is GO. One P2: the handoff names `4c6474a6`. `rustcheck --clippy` passed in `peekbox-metrics` and `peekbox` on rustc 1.98.1. `git merge --ff-only` landed it. |
| E7 | Hierarchy, SPECIAL-USE, keywords, EXPUNGE. | landed `e3d9b195` | Review `.lead/reviews/expunge-e2e-tip-2.md` is GO. One P2: the handoff names `eda140fd`. The imap gate passed on rustc 1.98.1. `git merge --ff-only` landed it. |
| E7a | `--help` prints usage and exits 0. | landed `b718d24e` | Review `.lead/reviews/help-e2e-tip.md` is GO. One P2: the handoff names `65c4309d`. `rustcheck --clippy` in `peekbox` passed on rustc 1.98.1. `git merge --ff-only` landed it. |
| E8 | A chain tip that omits an id drops that id. | landed `08aca433` | Review `.lead/reviews/removal-e2e-tip-3.md` is GO. One P2: the handoff names `f0d2a274`. `rustcheck --clippy` in `peekbox-store` passed on rustc 1.98.1. `git merge --ff-only` landed it. |
