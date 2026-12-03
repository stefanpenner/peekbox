# BRIEF ADDENDUM — E2E (peekbox)

Source: real end-to-end run on 2026-11-28 (`~/e2e-mail/RESULTS.md`, `~/e2e-mail/FINDINGS.md`). Stefan: "Fix issue, and continue to
iterate until it's correct, performant, secure and wonderful." This addendum is in scope now. When DONE-E2E is written:
tag **v0.1.2** on the final tip and push master + tag (repo is public).

## peekbox bugs (with repros; harness: `~/e2e-mail/run-e2e.sh`, IMAP client helper `~/e2e-mail/imap_raw.py`)
1. **P0 contract (peekbox half):** `crates/peekbox-store/src/catalog.rs` `RawList` (~L997, deny_unknown_fields) lacks `uidnext`,
   so every jhoard list doc is skipped silently → `LIST "" "*"` empty, `SELECT INBOX` → `NO no mailbox` on a bucket with 369 msgs.
   Fix per the decided contract (jhoard stops writing `uidnext` in list docs; rows gain `parent`, roles widen). Own the vectors
   (`docs/vectors/`). Add `peekbox_store_rejected_docs_total{kind,reason}` + WARN log on any skipped doc.
2. **P1 UIDs:** wire UID = FNV-1a(jmap_id)|0x80000000 (`peekbox-store/src/uid.rs`), UIDNEXT = max+1. Repro: UIDNEXT 4265753398,
   3 new messages got UIDs 4097830112/4131385350/4148162969 at seq 253-255, UIDNEXT unchanged; `UID SEARCH UID 4265753398:*` misses them.
   Breaks RFC 3501 §2.3.1.1 and UID-based client sync. Implement the shared UID design: serve manifest uids verbatim; UIDNEXT/UIDVALIDITY
   from the manifest; seq = uid rank. Remove FNV synth (and its collision path). Update TLA+/Lean/EP-BVA where uid logic lives. Gate U1.
3. **P1 NUL:** `FETCH 1:* (BODY.PEEK[])` on INBOX → `NO store`, zero data, because one message has a NUL (`fetch.rs reject_nul`). Decision:
   never fail a multi-message FETCH for one message. Advertise and implement **BINARY (RFC 3516)** so `BINARY.PEEK[]` returns exact bytes as
   literal8 `~{n}`; for non-BINARY `BODY[]`/`RFC822` replace each NUL with 0x80 (Dovecot precedent; same length, RFC822.SIZE unchanged).
   Gate X1/X2.
4. **P1 non-ASCII names:** LIST sends `Ünïcode 📬` as a raw UTF-8 literal; EXAMINE fails in every form (quoted UTF-8 → `BAD command unknown`,
   literal → `BAD literal`, mUTF-7 `&ANw-n&AO8-code &2D3c7A-` → `NO no mailbox`). Decision: modified UTF-7 (RFC 3501 §5.1.3) on the wire for
   LIST/LSUB/STATUS and accepted on SELECT/EXAMINE/STATUS/LIST patterns; reject non-ASCII 8-bit names unless UTF8=ACCEPT is ENABLEd (RFC 6855,
   optional, nice to have). Also fix sync-literal mailbox arguments (`BAD literal`). Gate X3.
5. **P1 perf — every command is O(messages):** each command (even NOOP, FETCH FLAGS) does 1 LIST + ~12 GET + 1 HEAD per message in the
   selected mailbox (INBOX 259 → 259 HEADs; ~80-200 ms per FETCH). Targets (gate S1-S4): NOOP HEAD 0 / GET ≤ 2 / LIST ≤ 1 / p50 ≤ 25 ms;
   warm EXAMINE HEAD ≤ 5 / GET ≤ 20 / LIST ≤ 3 / ≤ 150 ms; FETCH one BODY.PEEK[] HEAD ≤ 1 / GET ≤ 2 / ≤ 50 ms; FETCH 1:* FLAGS HEAD ≤ 5 / ≤ 150 ms.
   Ideas: manifests are immutable and keyed by content hash → cache parsed manifests and the computed view by key; remember verified
   blob keys (blobs are never deleted, so "exists" is permanent once seen); poll LIST at most once per idle_poll interval per mailbox
   per process, not per command; completeness check only for manifests not seen before. Keep the safety rules of visible_view intact.
6. **P2 metrics:** add `peekbox_store_up` (1/0 from the last store request) and a `/readyz` on the metrics port (503 while the store is
   unreachable). Keep `peekbox_garage_request_duration_seconds_count{op}` (the gate reads it).
7. **P3 hierarchy + roles:** show `Archive/2025` with delimiter `/`, `\HasChildren`/`\HasNoChildren`, correct `%` vs `*`; SPECIAL-USE
   (RFC 6154) attributes from the widened role set; advertise SPECIAL-USE. Gate X4/X5.
8. **P3 keywords:** show pass-through keywords from manifest flags (e.g. `$label1`) in FLAGS; include them in the FLAGS response. Gate X6.
9. **P3 reconcile:** serve the `jhoard-removed` folder; an entry leaving a selected mailbox is an EXPUNGE (and IDLE notifies). Gate N3-N5.
10. **P3 `--help`:** `peekbox --help` prints `peekbox: config`. Print usage, exit 0. Gate H2.

## Gate checks that are peekbox's: B2-B3, I1-I5, W0-W3, A1, S0-S4, U1, X1-X6, N1-N5 (serving half), O2, O5.

## Shared: contract fix (decided — implement exactly this on both sides)

Root cause of the P0: jhoard writes `uidnext` (and `uidvalidity` in contact docs) into mailbox-list / contact docs; peekbox's
`RawList` / `RawContact` are `deny_unknown_fields` without those keys, so every list doc is silently skipped → empty LIST.

Decision:
1. **Strict parsing stays.** peekbox keeps `deny_unknown_fields` (unknown keys in an untrusted store are a bug, not a feature).
   Tolerating unknown fields would just hide the next drift.
2. **Contract v1 gets an explicit, single source of truth: peekbox `docs/STORAGE.md` (peekbox owns the spec)**, mirrored in
   jhoard `spec/STORAGE-CONTRACT.md` and jhoard `.lead/GARAGE-CONTRACT.md` (keep that file uncommitted). Every doc kind gets an
   exact key list in the spec:
   - mail manifest: `v, seq, parent, kind, account, mailbox, uidvalidity, uidnext, jmap_state?, entries[]`
     entry: `uid, blob, size, internaldate, flags[], jmap_id`  (flags may now carry keywords, see below)
   - mailbox list doc: `v, seq, parent, kind, account, uidvalidity, jmap_state?, rows[]` — **no `uidnext`** (a list has no UIDs;
     jhoard stops writing it). Row: `id, name, role, parent` (`parent` = parent mailbox id or null — NEW, for hierarchy).
     `role` ∈ {inbox, archive, drafts, sent, junk, trash, null} (NEW: full JMAP role set for SPECIAL-USE).
   - contact doc: `v, seq, parent, kind, account, jmap_state?, entries[]` — **no `uidnext`, no `uidvalidity`** (jhoard stops writing them).
   Bump nothing (no deployment exists yet), but write the change log line in the spec.
3. **Shared conformance vectors.** peekbox owns `docs/vectors/*.json` (one canonical doc per kind, plus a few invalid ones
   with the expected reject reason). jhoard copies them into `spec/vectors/peekbox/` and has a test that its encoder produces
   byte-identical canonical JSON for the same inputs, and that its decoder accepts/rejects the same set. peekbox tests parse
   them. Any future drift fails a unit test in both repos, not just the e2e gate.
4. **No more silent skips.** peekbox: a listed doc that fails to parse/verify increments `peekbox_store_rejected_docs_total{kind,reason}`
   and logs one WARN with the key (no body). The e2e gate checks LIST, not this metric, but reviewers must see it.

## Shared: UID design (peekbox serves it, jhoard assigns it)

Decision: **UIDs are assigned once by the single writer (jhoard), persisted in the manifests, and served verbatim by peekbox.**
Drop FNV wire UIDs. peekbox stays strictly read-only on Garage; its state_dir is a cache only, never the source of UIDs
(two peekbox instances must give the same UIDs).
- Per mailbox: `uid` strictly increasing in assignment order, never reused; `uidnext` > every uid ever assigned in that mailbox
  (including removed ones). New mail always gets `uid >= previous uidnext`. Assignment order for a batch = JMAP `receivedAt`, then id.
- A message that leaves and later re-enters a mailbox gets a new uid. A flag change keeps the uid.
- `uidvalidity` is per mailbox, starts at 1, and changes only when the writer cannot keep the rules above (unmergeable fork,
  store reset, mailbox id reused). New value = max(old+1, unix seconds). peekbox must then send the new UIDVALIDITY and clients resync.
- Fork merge (two writers by accident): the merger keeps the uids of the confirmed parent chain; entries only in the losing branch get
  fresh uids >= uidnext. If two branches assigned the same uid to different messages, that is the case that bumps uidvalidity.
- peekbox: sequence numbers = rank by uid; UIDNEXT/UIDVALIDITY from the visible manifest; IDLE/NOOP report new mail as EXISTS
  growth at the end (and EXPUNGE for removed seqs, see reconcile).
- Update the TLA+ model (uid monotonicity + uidnext invariant across commit/fork/merge/prune) and the Lean kernel if UID logic lives there.

## Shared: deleted / moved mail (reconcile)

Decision: **folder views mirror the server; nothing is ever lost.**
- jhoard: on Email/changes `destroyed`, and on `updated` where mailboxIds lost a mailbox, the entry leaves that mailbox's next manifest.
  If the message is in no mailbox anymore (destroyed, or moved out of every folder), its entry is appended to a writer-owned
  pseudo-mailbox with id `jhoard-removed` (row name `Removed (backup)`, role null) with a fresh uid and its last flags. Blobs are never deleted (unchanged).
- A move INBOX→Archive therefore shows only in Archive; a destroyed message shows in `Removed (backup)`.
- peekbox serves `jhoard-removed` like any folder (read-only). Removing a message from a selected mailbox is an EXPUNGE to the client.
- Spec it in STORAGE.md ("Removal") and model it.

## Shared: hierarchy, roles, keywords
- Hierarchy: rows carry `parent`. peekbox builds full names with delimiter `/` (Archive/2025), `\HasChildren`/`\HasNoChildren`,
  and serves LIST patterns `*`/`%` correctly. A `/` inside a leaf name stays mapped to `_` (jhoard list_name) so names never split wrongly.
  Sibling name collisions: suffix ` (2)` deterministically by id order.
- Roles: RFC 6154 SPECIAL-USE attributes \Archive \Drafts \Sent \Junk \Trash; advertise SPECIAL-USE capability.
- Keywords: JMAP keywords map to IMAP flags: `$seen→\Seen, $flagged→\Flagged, $answered→\Answered, $draft→\Draft`; other keywords that are
  valid IMAP atoms (RFC 3501 atom, ≤ 64 bytes, not starting with `\`) pass through verbatim (e.g. `$label1`, `$Forwarded`); others are
  dropped and counted. PERMANENTFLAGS stays `()`.

## Rules for the loop (both leads)
- TDD: write the failing test first (unit/property/state-machine), see it fail, then fix. One concern per branch, as before.
- Keep green: TLA+ (TLC configs), Lean (`lake build`), EP/BVA tables (tests/EPBVA.md), fuzz targets (short run), rustcheck --clippy.
  Update the models and EP/BVA tables when the design changes (UIDs, removal, hierarchy, roles, keywords, contract keys).
- Gate: run `~/e2e-mail/run-e2e.sh --jhoard <tip> --peekbox <tip>` (it builds both from committed tips in Docker; takes ~10 min;
  output table at `~/e2e-mail/gate-runs/<run>/RESULT.md`). The gate tests the pair, so use the other repo's latest tip that has its
  half of the shared contract change (coordinate via the contract docs; both leads read each other's .lead/PROGRESS.md).
  Budgets are in `~/e2e-mail/BUDGETS.md`. Do not weaken a gate check or budget to get green; if a check is wrong, write why in
  PROGRESS.md and report it — the bot owns the gate script.
- Then a fresh whole-tree exhaustive pass: /code-review, /code-taste (no leaks), hostile-input — all GO on the final tip.
- Done = write `.lead/DONE-E2E` with: tip hashes of both repos used, the full green RESULT.md table pasted, review file names.
- Plain simple English (ASD-STE100) for any human-facing text (README, docs, logs, errors).
