tip: c0aae6c43278a65768bce11b77d321dcae7fd417
verdict: GO
tests: 13 passed, 0 failed (`cargo test --manifest-path crates/peekbox/Cargo.toml --all-targets`)
model: A write reply is one tagged line. That line is `NO [READ-ONLY] read-only`. `GET /metrics` shows a Garage sample after a store call. The same list sets the manifest count and the last prune time.
direction: closer. Each old finding now has a check that fails when that text is absent.

| old finding | status | evidence |
| The write test accepts `[READ-ONLY] read-only` from the `SELECT` line. | closed | `tests/server.rs:58` keeps the line that starts with `A4 `. Line 59 requires `NO [READ-ONLY] read-only` on that line. `session.rs:289` still builds that reply. |
| `GET /metrics` omits the Garage series and the manifest series. | closed | `serve.rs:74` wraps the store in `Metered`. `store.rs:87` records the Garage duration. `store.rs:97` sets the manifest count. `store.rs:112` sets the last prune time. `tests/server.rs:161` requires `peekbox_garage_request_duration_seconds`. Line 164 requires `peekbox_manifest_count`. Line 166 requires `peekbox_manifest_last_prune_timestamp_seconds`. |

errors: none. This pass checks the two old findings only.

tla: skip. This pass does not change the session states. TLC was not run.
