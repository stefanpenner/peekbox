GO aeff9a9a783b1e70eefdc2a97aeeec090a541324

No new P0. No new P1. No new P2. The old P3 stays. One P3 does not block.

| sev | cause | finding | file:line |
| P3 | `b64_decode` does not check unused bits in a short quantum | This tip does not change `decode_wire`. `&AOl-` still opens the same mailbox as `&AOk-`. The decoder does not panic. The result is not empty mail. | `crates/peekbox-imap/src/names.rs:472` |

Checked, not findings:

- `structure` parses the header once. It uses `fields`, then `field_text`, then `content_type`. A short header has no `Content-Type`. The result is `text/plain` and an empty body size. A bad parameter is skipped. `istr` failure returns `None`. Fetch then returns `NO`. It does not panic. The fields match the old two-scan path. `crates/peekbox-imap/src/body.rs:135`.
- `project` drops a list or contact document that has no child. An empty confirmed set yields an empty row set. The prior confirmed rows stay. A failed confirm does not show the new rows. This is a hide, not empty mail from a bad byte. `crates/peekbox-store/src/catalog.rs:642`.
- `mark_confirmed` uses indexes from the same slice. A bad parent does not panic. `crates/peekbox-store/src/catalog.rs:402`. `crates/peekbox-store/src/view.rs` uses the same child test.
- The diff does not change the IMAP byte parser, the literal rule, `decode_wire`, manifest `parse`, or TOML `from_toml`. A bad byte on those paths is still `BAD`, `NO`, or `Err`.

This pass did not run fuzz.
