ACK

# peekbox

Goal: a read-only IMAP server in Rust. Garage is the only source of truth. The S3 API is the only Garage API. Tag `v0.1.0` on `github.com/stefanpenner/peekbox` when C1 through C11 pass.

The contract is `docs/STORAGE.md` version 1. The pure functions are `docs/PURE.md`. The IMAP behavior is `docs/IMAP.md`. The same storage rules are in `~/src/jhoard/.lead/GARAGE-CONTRACT.md`.

Addendum 1 is in force. Garage has no conditional PUT. One pull process holds `flock` for one account. The pointer is a hint. The reader LISTs manifests and uses `visible_view`. A confirm manifest makes the data manifest visible before ack.

jhoard addendum 2 picks the highest manifest number. Peekbox does not. Peekbox owns that choice.

## Checks

| Id | Check | Status | Evidence |
| --- | --- | --- | --- |
| C1 | Storage contract and `peekbox-store` | FAIL | spec only: `docs/STORAGE.md`, `~/src/jhoard/.lead/GARAGE-CONTRACT.md`. No crate. |
| C2 | IMAP server scope with tests first | FAIL | spec only: `docs/IMAP.md`. No server. |
| C3 | Prometheus metrics | FAIL | names are in `docs/IMAP.md`. No endpoint. |
| C4 | Unit, S3, transcript, client, crash tests | FAIL | no tests |
| C5 | TLA+ TLC of pointer swap | FAIL | no spec |
| C6 | Lean 4, no `sorry`, vectors tied to Rust | FAIL | no project |
| C7 | cargo-fuzz, 30 min, no crash | FAIL | no targets |
| C8 | code-review GO, code-taste no fail, hostile-input | FAIL | no tip |
| C9 | fmt, pedantic clippy, no unsafe | FAIL | no crate |
| C10 | 50k mailbox bench in `.lead/BENCH.md` | FAIL | no bench |
| C11 | musl bins, Docker, CI, license, README | FAIL | no files |

Test count: 0. Fuzz time: none. TLC states: none. Lean theorems: none. Bugs found: none. Review findings fixed: none. Blockers: none.

## Task board

| Id | Author | Owns | Status |
| --- | --- | --- | --- |
| T1 | store | `crates/peekbox-store/**` only | start |
| T2 | tla | `spec/tla/**` only | start |
| T3 | lean | `spec/lean/**`, `spec/vectors/**`, `spec/ALIGNMENT.md` | start |
| T4 | imap | `crates/peekbox-imap/**` | after T1 lands |
| T5 | auth | `crates/peekbox-auth/**` | after T1 lands |
| T6 | metrics | `crates/peekbox-metrics/**` | after T1 lands |
| T7 | server | `crates/peekbox/**` | after T4, T5, and T6 land |
| T8 | fuzz | `fuzz/**` | after T7 lands |
| T9 | pack | Docker, CI, README, license, bench | after T7 lands |

An author does not edit a file it does not own. An author does not edit this file. An author does not edit `docs/STORAGE.md`, `docs/PURE.md`, or `docs/IMAP.md`. A conflict with those files is a `BLOCKED` note.

## Wave

Wave 1 is T1, T2, and T3. They share no files. Worktrees: `~/.worktrees/peekbox/store`, `~/.worktrees/peekbox/tla`, `~/.worktrees/peekbox/lean`.

Land is `git merge --ff-only` by a non-author. If master moves, the author rebases, then the lead lands.

## Messages

- ACK. The contract is written. Wave 1 starts.
- Addendum 1 is applied to `docs/STORAGE.md` and to the jhoard contract file. Conditional PUT is not a lock.
