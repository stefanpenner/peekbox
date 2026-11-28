tip: 1c2386c59dd05be60ecce20a2c253c19b148f29b
verdict: NO-GO
tests: 18 passed, 0 failed (`cargo test --manifest-path crates/peekbox-imap/Cargo.toml --offline --all-targets`)
model: The server is a read-only IMAP4rev1 session. The states are not authenticated, authenticated, and selected. Selected is always read-only. One command reads one snapshot through ReadStore. The wire uid is the view uid from synth_uid. A write gets `NO [READ-ONLY] read-only`. A plain socket sends `LOGINDISABLED` and rejects `LOGIN`.
direction: further. A sync literal sends a tagged reply and then drops bytes from the next command. That breaks the IMAP command boundary.

| sev | cause | finding | evidence |
| P0 | misread | A sync literal sends a tagged reply and then discards the next command. The codec stops so the server can send `+`. The client does not send the literal after a tagged reply. | `session.rs:189` drops `LiteralMode`. `session.rs:232` sets `discard`. Probe: `A2 SEARCH TEXT {4}` returns `A2 BAD literal`. The next line `A3 NOOP` returns `OOP BAD command unknown`. |
| P1 | breaks model | `LIST "" ""` returns no untagged LIST. IMAP4rev1 requires the hierarchy delimiter and the root name. | `session.rs:409`. Probe: `A1 LIST "" ""` returns only `A1 OK list`. |
| P1 | breaks model | The session never pins a mailbox. IDLE cannot end at `max_pin_secs`. A later read can emit a smaller set. | `mail.rs:20` passes pin `None`. `session.rs:389` does not record a pin start. No test names the pin or `max_pin_secs`. |
| P1 | error path | A store error during IDLE becomes an empty reply. The client sees no change. | `session.rs:103` uses `unwrap_or_default`. `exists_result` returns `Err(())`. No test. |

errors:
| failure point | error | expected or bug | handled at | context | test |
| sync literal | client waits for `+` | expected | `take_literal` sends BAD or NO and sets `discard` | tag is kept, mode is dropped, the next line loses `length` bytes | none |
| store read during IDLE | `read_mailbox` fails | expected | `poll_idle` returns empty | the cause becomes `()`, same bytes as no change | none |
| store read on FETCH, SEARCH, SELECT, LIST | `read_mailbox` or `get_blob` fails | expected | `NO store` | the cause becomes `()` | none |
| bad command text | parse failed | expected | `reply_line` returns BAD, or NO for a write | tag and command text | `close_unselect_logout_and_unknown`, `writes_are_rejected_as_read_only` |

tla: skip. The four phases were checked by hand. TLC was not run. The missing pin timeout is a missing Idle exit.
