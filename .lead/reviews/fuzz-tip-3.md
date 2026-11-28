tip: 3a1aa8152ec1d56d4089e46b9d216fcb0e5b9731
verdict: GO
model: The new harnesses call public functions. This commit does not edit a library crate.
mime stores the fuzz bytes with the public commit API. Session::push then runs SELECT and FETCH BODYSTRUCTURE.
mime does not call structure. manifest calls Manifest::parse and then canonical.
auth calls login_username, login_password, plain, oauthbearer, and xoauth2.
Each harness can return on bad input. The old OOM artifact stays. The commit adds no 40-hex corpus file.
direction: closer. The three targets reach MIME, manifest decode, and SASL through the public API.

| sev | cause | finding | evidence |

errors:
| failure point | error | expected or bug | handled at | context | test |
| set_policy | invalid policy | bug for retention 100 and pin 10 | mime.rs:26 returns before push | no error text | mime run, 0 crashes |
| JmapState::new | invalid token | bug for tokens e, m, c, and a | mime.rs:27 returns before push | no error text | mime run, 0 crashes |
| commit_mailbox_list | bad row or readback | bug for the inbox row | mime.rs:33 returns before push | no error text | mime run, 0 crashes |
| commit_mailbox | blob or confirm error | expected | mime.rs:42 returns before push | the body is the fuzz input | mime run, 0 crashes |
| Manifest::parse | bad JSON or a failed rule | expected | manifest.rs:8 returns | the bytes are the fuzz input | manifest run, 0 crashes |
| canonical | encoder failure | expected | manifest.rs:10 discards the error | the manifest already parsed | manifest run, 0 crashes |
| Directory::from_toml | bad config | bug for this fixed text | auth.rs:32 stops the process | expect text is directory | auth run, 0 crashes |
| login_username | denied | expected | auth.rs:10 discards the error | the bytes are the fuzz input | auth run, 0 crashes |
| login_password | denied | expected | auth.rs:11 and auth.rs:13 discard the error | the second call uses each half of the input | auth run, 0 crashes |
| plain | denied | expected | auth.rs:14 discards the error | the bytes are the fuzz input | auth run, 0 crashes |
| oauthbearer | denied or secret_file | expected | auth.rs:15 discards the error | a parsed message can read the secret file | auth run, 0 crashes |
| xoauth2 | denied or secret_file | expected | auth.rs:16 discards the error | a parsed message can read the secret file | auth run, 0 crashes |

tla: skip. No new state machine.
