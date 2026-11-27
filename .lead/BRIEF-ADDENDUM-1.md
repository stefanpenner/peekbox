# Brief addendum 1: Garage has no conditional writes

This adds to the brief. It does not replace it. It changes C1 and C5.

Fact: Garage does not support conditional writes (If-None-Match, If-Match). Garage ignores those headers and gives no error. Garage has no object versioning. Source: https://garagehq.deuxfleurs.fr/documentation/reference-manual/known-issues/

Design rules for the storage contract (C1):

1. Do not use a conditional PUT for mutual exclusion.
2. One writer for each account. Enforce it outside Garage: one pull process for each account, and a local `flock` on its host. Write this rule in `docs/STORAGE.md`.
3. The scheme must stay safe when two writers run by accident.
4. Manifests are immutable. Each manifest key has a monotonic sequence number (zero-padded, so LIST order is sequence order).
5. HEAD (the pointer object) is a hint only. A reader can also LIST the manifest prefix and pick the highest complete manifest. A manifest is complete only when all blobs that it names exist.
6. Each manifest names its parent sequence number. A reader can then find a fork (two manifests with the same parent, or a parent that is not the previous one). The server emits a metric for a fork (`peekbox_manifest_fork_total` or similar, label `account`) and the docs give an alert rule.

TLA+ (C5): model two writers that race, and HEAD as last-writer-wins. Keep the C5 invariants. Add: a reader never picks an incomplete manifest; a fork is always detected (the metric fires); a fork never makes a visible message disappear for a reader that follows the chosen rule. Record state counts.

Pull tool contract: put these rules in `~/src/jhoard/.lead/GARAGE-CONTRACT.md` too.
