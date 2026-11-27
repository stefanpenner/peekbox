# Brief: peekbox

You are the lead. Load `~/.ai/skills/lead/SKILL.md` and follow it. Load other skills by path from `~/.ai/skills/` when the lead skill names them: `code-review`, `code-taste`, `tla-plus`, `lean`, `hostile-input`, `asd-ste100`, `change`, `fix`, `unstuck`.

Owner: Stefan. Owner words: "Do a thin rust server on garage, verified with tla+ and lean, TDD and passes exhaustive /code-review. New oss repo, give it a fun name. Simple, tested, readable and verified is expected." And: "Ensure it also passes my code-taste skill exhaustively."

## 1. Goal

`peekbox` is a read-only IMAP server in Rust. Its single source of truth is Garage (S3 API only, no K2V). Tag `v0.1.0` on `github.com/stefanpenner/peekbox` when all checks in section 2 pass.

Name: `peekbox` (pun on BODY.PEEK: you can look, you cannot touch). The name is free on GitHub and crates.io. Repo dir: `~/src/peekbox`. Worktrees: `~/.worktrees/peekbox/<topic>`.

## 2. Checks

Copy these to `.lead/PROGRESS.md`. Each check is FAIL until its evidence exists.

- C1 Storage contract. `docs/STORAGE.md` (versioned, v1) and a small crate `peekbox-store` (or module) that the pull tool can use. Content: immutable content-addressed message blobs (key from sha256 of the raw message). One manifest for each account and mailbox: UIDVALIDITY, UIDNEXT, entries `uid -> {blob, flags, internaldate, size, jmap_id}`. Commit is atomic: write blobs, then write a new immutable manifest object, then swap a small pointer object (or an equal write-then-commit design). A reader always sees one whole snapshot. The pull tool never deletes a blob or a visible entry. The pull tool is `jhoard` in `~/src/jhoard` (a separate lead runs there). Read its `.lead/PROGRESS.md`, README and `Sink` trait. Do not edit its source files and do not message its session. Write the agreed contract to `~/src/jhoard/.lead/GARAGE-CONTRACT.md` (new file, only that file). If the two designs conflict, peekbox owns the spec.
- C2 Server scope works, with tests written first: CAPABILITY; LOGIN and AUTHENTICATE PLAIN/LOGIN (one IMAP-only password per user, argon2 hash in config); AUTHENTICATE OAUTHBEARER and XOAUTH2 checked by token introspection against Authelia (URL and client in config); LIST, LSUB, STATUS, NAMESPACE, ID; SELECT and EXAMINE always read-only with `[READ-ONLY]`; FETCH of FLAGS, UID, INTERNALDATE, RFC822.SIZE, RFC822, RFC822.HEADER, RFC822.TEXT, ENVELOPE, BODY, BODYSTRUCTURE, BODY[section]<partial>, BODY.PEEK; UID FETCH and UID SEARCH; SEARCH on metadata and header/body substring (simple first); NOOP, CHECK, CLOSE, UNSELECT, LOGOUT; IDLE that polls the manifest pointer. Every write command (APPEND, STORE, COPY, MOVE, EXPUNGE, CREATE, DELETE, RENAME, SUBSCRIBE, UNSUBSCRIBE) gets `NO`. TLS on 993. No plaintext auth (LOGINDISABLED without TLS). A user maps to one or more accounts; no user can read another account. IMAP4rev1 first; IMAP4rev2 only where cheap.
- C3 Metrics. A Prometheus endpoint: connections, auth success and failure (by mechanism), command latency histogram by command, errors by type, Garage request latency and errors, cache hit ratio, manifest age per account and mailbox. Label `account`.
- C4 Tests. Unit tests; integration tests against an object_store InMemory backend AND a real S3 server (real Garage if you can run it on this Mac; Docker is installed but the daemon is off, you may start Docker Desktop; else a Garage binary or an S3 emulator such as `s3s-fs`); scripted IMAP transcript conformance tests; a real-client smoke test (an IMAP client crate, `curl imap://`, and Thunderbird-like flows: CAPABILITY, LOGIN, LIST, SELECT, FETCH 1:* (FLAGS UID RFC822.SIZE BODY.PEEK[HEADER.FIELDS (...)]), UID SEARCH, IDLE); crash and consistency tests (pointer swap during a read, a missing blob, a torn manifest).
- C5 TLA+. A TLC model of the pull writer and the server reader on Garage with eventual consistency and the pointer swap. Invariants: the reader never sees a manifest that names a missing blob; UIDs strictly increase and are never reused in one UIDVALIDITY; UIDVALIDITY is stable; a message once visible never disappears; the server never sends an S3 write. Run `~/.ai/bin/tlc`. Record distinct states, total states and depth. A counterexample is a finding: fix the design or the model, and say which.
- C6 Lean 4. `lake build` with no `sorry` and no new `axiom`. Theorems: sequence number <-> UID map is a bijection on the snapshot; sequence-set and UID-set parsing to ranges is correct (`*`, reversed ranges, empty mailbox); BODY[section]<partial> slicing stays in bounds; manifest merge is monotonic (entries and UIDNEXT never shrink); write-command rejection is total (every write command gets NO). Each theorem names the Rust function it models, and a test vector file ties the two.
- C7 Fuzz. cargo-fuzz targets: command parse through the server loop, sequence sets, section and partial, BODYSTRUCTURE on hostile MIME, manifest decode, auth (SASL inputs). Each target runs at least 30 minutes with no crash, or until you fix every finding. Record time, execs and findings.
- C8 Reviews. Exhaustive `code-review` GO on the final tip. Exhaustive `code-taste` grade with no fail mark on the final tip. A `hostile-input` pass on network input, MIME input, manifests and config. Record each finding and its fix.
- C9 Quality. `cargo fmt --check`; `cargo clippy --all-targets -- -D warnings -W clippy::pedantic`; `#![forbid(unsafe_code)]`; few dependencies; small modules; doc comments.
- C10 Perf. Bench on a 50k-message mailbox: SELECT latency (cold and warm cache), FETCH throughput (headers and full bodies), UID SEARCH latency. Record in `.lead/BENCH.md`.
- C11 Ship. Static release binaries for x86_64 and aarch64 linux musl (cross build; record size), a small Dockerfile, an example config, `.github/workflows/ci.yml` (GitHub Actions may fail because of a billing problem; do not wait on it; the local full gate decides), MIT or Apache-2.0 license (dual is fine), README and docs in ASD-STE100 English.

## 3. Rules

- Stack (pin exact versions; imap-codec 2.x is alpha, io-imap is young): `imap-codec`/`imap-types`, `io-imap` server side if it helps (else imap-codec directly), `mail-parser` for MIME (it has no BODYSTRUCTURE writer; write a small mapper), `object_store` (aws, with Garage settings: path style, region `garage`, custom endpoint) or `opendal`, `tokio`, `tokio-rustls` with rustls 0.23, `argon2`, a small SASL crate or a small hand SASL module, `prometheus-client` or equal.
- The server never writes to S3. Enforce it in code (a read-only store trait) and in the TLA+ model and in a test.
- The server is cattle. A local cache is allowed; it must rebuild from Garage and its loss must not change results.
- Simple and readable before clever. Correct, then reliable, then fast.
- TDD: a failing test before each feature. A worker does not edit or delete a check.
- No `unsafe`. No secrets in the repo, logs or tests (generate test hashes in tests).
- Do not touch the NAS, ser9, Garage on the NAS, ssh, or any secret store. Do not edit `~/src/jhoard` except the one file in C1. Do not edit devlayer. Do not stop or message other sessions (`jhoard`, `sc-callpop-author`, `grok-stef`).

## 4. Authority

Work to the goal with no questions. You may create the public repo `stefanpenner/peekbox` with `gh repo create --public`, push branches and main, and push the tag `v0.1.0` when all checks pass. You may start Docker Desktop and run local containers or binaries. You may install dev tools with cargo, rustup targets, or brew. Acts that need the owner: anything on the NAS, ser9 or the network outside this Mac; any secret; any other repo; any post, issue or PR outside peekbox.

## 5. Budget

Work until the checks pass. If no check changes from FAIL to PASS in 3 hours, run `unstuck` once, then write `BLOCKED` in the progress file with the need.

## 6. Progress file

`~/src/peekbox/.lead/PROGRESS.md`. Write `ACK` first. Keep the check table current with evidence paths and numbers. At the end write `DONE` and a final report section with: repo URL, storage contract summary, TLA+ invariants and state counts, Lean theorem list, test counts by type, fuzz time/execs/bugs, code-review and code-taste findings and fixes, binary sizes, perf numbers, what is not done, and the deployment changes needed on Garage, the NAS, ser9 and in devlayer PR #94 (describe only; do not make them).
