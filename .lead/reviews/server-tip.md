tip: 3bbc55102c15002bbc761938d140d3ef9934e85c
verdict: NO-GO
tests: 12 passed, 0 failed (`cargo test --manifest-path crates/peekbox/Cargo.toml --all-targets`)
model: The process owns the TLS listener, the optional plain listener, and `GET /metrics`. A socket is not authenticated, then authenticated, then selected. Selected is read-only. A write returns `NO [READ-ONLY] read-only`. One command uses one snapshot. The server does not commit or delete. Pin age ends IDLE and the session at `max_pin_secs`. The server records every series in `docs/IMAP.md`.
direction: further. The write reply is not locked by a test. The scrape omits the manifest series and the Garage series.

| sev | cause | finding | evidence |
| P1 | other | The write test cannot fail when the write reply loses `[READ-ONLY] read-only`. `SELECT` already sends that text. | `crates/peekbox/tests/server.rs:54` reads to the first `A4 NO`. Lines 57 and 60 search the whole buffer. `crates/peekbox-imap/src/session.rs:686` puts `[READ-ONLY] read-only` on the `SELECT` line. The asserts do not require that text on the `A4` line. |
| P1 | breaks model | `GET /metrics` does not show the Garage series or the manifest series. The server never records a sample for them. | `crates/peekbox/src` never calls `observe_garage`, `set_manifest_count`, or `set_manifest_last_prune`. `docs/IMAP.md:79` names the Garage series. `docs/STORAGE.md:217` says the server reads the manifest count and the prune time. An empty family is absent from the text (`crates/peekbox-metrics/src/lib.rs:390`). |

Checked and held: TLS login and one `FETCH` (`server.rs:44`, UID assert at line 58). `peekbox_connections` (`server.rs:137`). `ReadStore` only (`serve.rs:69`, `store.rs:30`). `main.rs` does not commit or delete. The test builds the certificate with `rcgen` (`server.rs:327`) and the argon2 hash with `phc` (`server.rs:277`). Commit `d7decdb` has no PEM and no real secret. IDLE ends at `max_pin_secs` (`server.rs:105`, `session.rs:114`).

errors:
| failure point | error | expected or bug | handled at | context | test |
| `STORE` after login | write command | expected | `session.rs:289` returns `NO [READ-ONLY] read-only` | the tag is kept | `login_select_fetch_and_reject_write` does not lock that text on the `A4` line |
| IDLE pin age | pin reached `max_pin_secs` | expected | `poll_idle` sends `* BYE` and sets logout | `serve.rs:205` sets the limit. `serve.rs:375` polls | `idle_ends_at_the_pin` |
| store read failure | `NO store` | expected | `serve.rs:426` matches a line that ends with ` NO store` | the label is the first account | no server test |
| bad config, TLS, bind, or store open | static `config`, `tls`, `bind`, or `store` | expected | `main.rs:14` prints that word and exits 1 | the cause is not kept. The text has no secret | config tests cover the secret echo only |

tla: skip. The store spec does not include the IMAP session. TLC was not run. The IDLE pin exit is the timeout in `poll_idle`.
