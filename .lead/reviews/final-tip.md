tip: e5084a500af2ea438a4dd6d28a296c94e30fbad8
verdict: NO-GO
model: Peekbox is a read-only IMAP server. Garage holds the blobs and the manifests. The server never deletes a blob. A user may read only the accounts in the directory. Client bytes, MIME bytes, manifest bytes, and config bytes are hostile. One command uses one snapshot.
direction: further. The shared literal path stays correct. FETCH ENVELOPE panics, and the fork counter stays at zero.

| sev | cause | finding | evidence |
| P0 | error path | A From value with `>` before `<` panics. FETCH ENVELOPE calls `angle_name`. The slice uses the first `>`, so the end is before the start. Take the `>` that follows `<`. When that `>` is absent, return none. | `crates/peekbox-imap/src/body.rs:286`. `crates/peekbox-imap/src/fetch.rs:65` calls `envelope`. Probe: `From: a>b <a@b.com>` then `A2 FETCH 1 (ENVELOPE)`. Panic text: `byte range starts at 5 but ends at 1`. |
| P1 | breaks model | A fork does not add one to `peekbox_manifest_fork_total`. The admin field `pruned_total` is dropped. Manifest age is never set. Record the fork from the view. Copy `pruned_total`. Set the age from the object time. | `docs/STORAGE.md:219`. `docs/IMAP.md:84`. `crates/peekbox/src/store.rs:68` keeps only `last_prune_unix`. No server call reads `VisibleView.fork` or calls `inc_manifest_fork`, `inc_manifest_pruned`, or `set_manifest_age`. |

errors:
| failure point | error | expected or bug | handled at | context | test |
| From value with `>` before `<` | slice end before start | bug | not handled. `body.rs:286` panics | FETCH ENVELOPE. The worker thread ends | none. `read.rs:44` uses a safe From |
| literal header not in the buffer | header miss | expected | `session.rs:272` and `gate.rs:302` | BAD, or Need when the line has no end | `read.rs` padded literal test and `gate.rs:594` |
| non-sync body still short | body is not here yet | expected | `session.rs:259` and `gate.rs:288` set discard | the discard count is the rest of the length | same tests |
| bad password, PLAIN, LOGIN, or bearer token | authentication failed | expected | directory login and `accept` | static NO. The text has no secret | auth crate tests |
| bad config text | config | expected | `Config::from_toml` and `Directory::from_toml` | static `config`. Size cap is 1 MiB | `config.rs` tests |
| bad manifest JSON or a parent at or above seq | invalid | expected | `Manifest::parse` and `check_shape` | static invalid. The walk also has a seen set | `manifest.rs:472` |
| store read failure | NO store | expected | session command paths and `idle_store_error` | the line ends with `NO store` | idle store test |
| metrics bytes | junk, short head, or timeout | expected | `http.rs:51` stops at 8 KiB or 2 seconds | 404 or close. No panic | `server.rs:230` |

tla: skip. The TLA model is already checked. TLC was not run.

grade: leak. No fail mark.

| file | isolate | perf | read | note |
| crates/peekbox-imap/src/session.rs | leak | ok | ok | The byte loop and every command share one file. |
| crates/peekbox-imap/src/body.rs | ok | ok | — | Hot header scan. |
| crates/peekbox-imap/src/fetch.rs | ok | leak | ok | A FLAGS fetch still loads every blob. |
| crates/peekbox-imap/src/section.rs | gold | gold | — | The slice stays in range. |
| crates/peekbox-imap/src/seqset.rs | ok | ok | ok | The span stops at the mailbox count. |
| crates/peekbox/src/gate.rs | leak | ok | ok | The literal policy is a second copy. |
| crates/peekbox/src/serve.rs | leak | leak | ok | Each read starts one thread and waits. |
| crates/peekbox/src/http.rs | gold | ok | gold | The head stops at 8 KiB. |
| crates/peekbox/src/config.rs | ok | ok | ok | The cap is 1 MiB. Debug hides secrets. |
| crates/peekbox-auth/src/plain.rs | ok | ok | ok | An authzid must match the user. |
| crates/peekbox-auth/src/bearer.rs | ok | ok | ok | The subject must match the claim. |
| crates/peekbox-auth/src/config.rs | ok | ok | ok | A name is capped. A NUL is rejected. |
| crates/peekbox-store/src/manifest.rs | ok | ok | ok | Unknown fields and a bad parent fail. |
| crates/peekbox/src/store.rs | leak | ok | ok | The read path records count and prune time only. |

```
crates/peekbox-imap/src/session.rs
L0 push
L1   step
L2     step_command
L3       dispatch
L4         run core

crates/peekbox/src/gate.rs
L0 push
L1   step
L2     step_command
L3       dispatch
L4         authenticate core

crates/peekbox-imap/src/fetch.rs
L0 fetch_lines
L1   one_item
L2     envelope core

crates/peekbox-imap/src/body.rs
L0 envelope
L1   angle_name core

crates/peekbox/src/http.rs
L0 run
L1   one
L2     is_metrics core

crates/peekbox/src/config.rs
L0 from_toml
L1   validate core

crates/peekbox-store/src/manifest.rs
L0 parse
L1   check_shape core
```

leaks:
- `session.rs` and `gate.rs` — isolate — two copies of the literal reject
- `mail.rs:34` — perf — a FLAGS fetch loads every raw blob
- `serve.rs:388` — perf — each read starts a thread and waits

hostile:
| input | result |
| network | No panic found. The line cap is 1 MiB. A non-sync literal sets discard. `{05+}` and `{5+}` share `literal_header_end`. A miss does not return Out and keep the same buffer. |
| MIME | Fail. `body.rs:286` panics on `From: a>b <a@b.com>`. |
| manifest | No panic found. Bad JSON returns invalid. A parent cycle is rejected. The walk has a seen set. |
| config | No panic found. The cap is 1 MiB. A NUL is rejected. Debug does not show secrets. |
