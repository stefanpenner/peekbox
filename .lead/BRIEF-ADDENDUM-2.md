# Addendum 2: auto-prune manifests (from Stefan, Nov 27 2026)

Manifests must never build up forever. Change the contract:

- Compaction: the writer periodically (every N commits or daily) writes a full
  "snapshot" manifest (confirmed, complete state, parent = current tip). Readers start
  from the newest confirmed snapshot and only replay manifests after it.
- Prune: manifests older than the newest snapshot AND older than a retention
  window (default 7 days, configurable; must exceed the longest IMAP session / IDLE
  pin, document the bound) are deleted by the writer only. This is the single
  exception to "writer never DELETEs": DELETE is allowed on manifests/ keys strictly
  older than the retained snapshot. Blobs are never deleted. Server stays read-only
  (HEAD/GET/LIST only).
- Reader must tolerate a manifest disappearing mid-read (re-list, fall back to newest
  snapshot) and must never show fewer messages because of a prune.
- Metrics: manifest count per mailbox, last prune time, pruned total; alert if count
  grows past a threshold or prune hasn't run in 2x its interval.
- TLA+: add Compact and Prune actions; invariants: a reader never loses a visible
  message; prune never removes the newest snapshot or anything newer; no reader
  pinned within the retention window is broken.
- Lean: prove the prune selector only picks keys strictly older than the retained
  snapshot.
- Tell jhoard (the writer) via ~/src/jhoard/.lead/GARAGE-CONTRACT.md.
