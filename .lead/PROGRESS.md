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
| C1 | Storage contract and `peekbox-store`, including snapshot compact and prune | FAIL | spec: `docs/STORAGE.md`, `~/src/jhoard/.lead/GARAGE-CONTRACT.md`. No crate. |
| C2 | IMAP server scope with tests first | FAIL | spec only: `docs/IMAP.md`. No server. |
| C3 | Prometheus metrics, including manifest count, last prune time, and pruned total | FAIL | names are in `docs/IMAP.md`. No endpoint. |
| C4 | Unit, S3, transcript, client, crash tests | FAIL | no tests |
| C5 | TLA+ TLC with Compact, Prune, and StateNeverAheadOfData | FAIL | Tip `c56bee3` on branch `tla`. Prefix stops at `WireStable`: 92124 states, 25592 distinct, depth 12. Reorder stops at `WireStable`: 73646 states, 17235 distinct, depth 11. Invariants were not weakened. The reader rule is changed. TLC must be run again. |
| C6 | Lean 4, no `sorry`, vectors tied to Rust, prune selector proof | FAIL | `lake build` 22 jobs on tip `a7a91c8`. Review GO in `.lead/reviews/lean-tip-2.md`. No `sorry`. Rust tests do not load `spec/vectors` yet. |
| C7 | cargo-fuzz, 30 min, no crash | FAIL | no targets |
| C8 | code-review GO, code-taste no fail, hostile-input | FAIL | no tip |
| C9 | fmt, pedantic clippy, no unsafe | FAIL | no crate |
| C10 | 50k mailbox bench in `.lead/BENCH.md` | FAIL | no bench |
| C11 | musl bins, Docker, CI, license, README | FAIL | no files |
| C12 | Prune safety: selector, no blob DELETE, server read-only, pin bound | FAIL | spec only: `docs/STORAGE.md` section "Compact and prune". No test. |
| C13 | Sync state on the confirm manifest, no `pull.json`, fork is not an overwrite | FAIL | spec: `docs/STORAGE.md` section "Sync state". No test. |

Test count: 0. Fuzz time: none. TLC states: none. Lean theorems: none. Bugs found: none. Review findings fixed: none. Blockers: none.

## Task board

| Id | Author | Owns | Status |
| --- | --- | --- | --- |
| T1 | store `01a21dba-2eb9-7fc2-b45e-b33f861c1000` | `crates/peekbox-store/**` only | NO-GO `8d580f8`, repair |
| T2 | tla `01a21dba-2eb9-7fc2-b45e-b34c46055c6b` | `spec/tla/**` only | running |
| T3 | lean `01a21dba-2eb9-7fc2-b45e-b35e19f7a246` | `spec/lean/**`, `spec/vectors/**`, `spec/ALIGNMENT.md` | landed `a7a91c8` |
| T4 | imap | `crates/peekbox-imap/**` | after T1 lands |
| T5 | auth | `crates/peekbox-auth/**` | after T1 lands |
| T6 | metrics | `crates/peekbox-metrics/**` | after T1 lands |
| T7 | server | `crates/peekbox/**` | after T4, T5, and T6 land |
| T8 | fuzz | `fuzz/**` | after T7 lands |
| T9 | pack | Docker, CI, README, license, bench | after T7 lands |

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
- T1 tip `8d580f8` is NO-GO. 35 tests passed. The review is `.lead/reviews/store-tip.md`. The tip stays in `.lead/archive/store-8d580f8.md`. The same author repairs. C1 and C13 stay FAIL.
