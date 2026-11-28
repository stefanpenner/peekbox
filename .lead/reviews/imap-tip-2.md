tip: aacfd412990f8d1bbe0d5a8b85ba7c2dc5845aef
verdict: GO
tests: 22 passed, 0 failed (`cargo test --manifest-path crates/peekbox-imap/Cargo.toml --offline --all-targets`)
model: The server is a read-only IMAP4rev1 session. Selected state keeps a mailbox pin. A sync literal reject leaves the next command in place. `LIST "" ""` returns the root. IDLE ends when the pin age reaches `max_pin_secs`. A store error during IDLE is a visible `NO`.
direction: closer. Each old finding now has a session path and a test that fails when that path is removed.

| old finding | status | evidence |
| A rejected sync literal drops bytes from the next command. | closed | `session.rs:257` keeps the bytes after a sync `{n}` marker and does not set `discard`. `a_sync_literal_keeps_the_next_command` expects `A3 OK` and rejects a reply that contains `OOP`. |
| `LIST "" ""` returns no untagged LIST. | closed | `session.rs:470` returns `hierarchy_root`. `list_empty_name_returns_the_delimiter_and_the_root` expects `* LIST`, `\Noselect`, `/`, `""`, and `A1 OK`. |
| The session never pins. IDLE does not end at `max_pin_secs`. | closed | `session.rs:384` stores the pin and the start time. `session.rs:436` compares the age with `max_pin_secs`. `session.rs:114` sends `* BYE` and logs out. The shrink read returns `A2 NO` and no `EXISTS`. `the_session_pins_the_mailbox_and_idle_ends_at_max_pin_secs`. |
| A store error during IDLE becomes an empty reply. | closed | `session.rs:119` calls `idle_store_error`. That sends `A2 NO` and the text `store`. `a_store_error_during_idle_is_visible`. |

errors:
| failure point | error | expected or bug | handled at | context | test |
| sync literal | client waits for `+` | expected | `take_literal` returns BAD or NO and leaves the tail | the tag stays, the next command is not discarded | `a_sync_literal_keeps_the_next_command` |
| pin age during IDLE | the pin reached `max_pin_secs` | expected | `poll_idle` sends `* BYE` and sets logout | the selected mailbox and the idle tag are cleared | `the_session_pins_the_mailbox_and_idle_ends_at_max_pin_secs` |
| shrunk mailbox | the pin is not covered | expected | the read returns `NO store` and no `EXISTS` | the account and the mailbox stay selected | same test |
| store read during IDLE | `read_mailbox` fails | expected | `idle_store_error` returns tagged `NO store` and leaves IDLE | the idle tag is the tag in the reply | `a_store_error_during_idle_is_visible` |

tla: skip. The pin timeout is one Idle exit. TLC was not run.
