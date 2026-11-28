tip: 2c210ae691e7abb73be8ae277d899882ccdfeec1
verdict: GO
model: A cargo-fuzz harness calls public IMAP functions. This change does not edit a library crate.
command calls Session::push, Session::poll_idle, parse_set, resolve_sequence, resolve_uids, and is_write.
section checks slice_partial against the same length rule. literal sends one declared literal and the same raw bytes.
A seed is a spec vector or the short transcript. A file with a 40-digit hex name is not a seed.
The tip tracks 83 corpus files and 0 hex names. fuzz/.gitignore:3 ignores a future 40-hex corpus name.
The rule does not ignore a named seed or the OOM artifact. The artifact stays in the tip.
direction: closer. The drop removes the generated corpus, and the ignore rule ignores a future 40-hex corpus name.

| sev | cause | finding | evidence |

errors:
| failure point | error | expected or bug | handled at | context | test |
| set_policy | invalid policy | bug for retention 100 and pin 10 | common.rs:29 stops the process | expect text is policy | none. The recorded runs show init passed |
| JmapState::new | invalid token | bug for tokens e, m, c, and a | common.rs:30 stops the process | expect text is state | none. The recorded runs show init passed |
| commit_mailbox_list | bad row or readback | bug for the inbox row | common.rs:38 stops the process | expect text is list | none. The recorded runs show init passed |
| commit_mailbox | lock, size, or readback | bug for the one mail | common.rs:47 stops the process | expect text is mail | none. The recorded runs show init passed |
| non-UTF-8 bytes | from_utf8 fails | expected | command.rs:22 returns | push already accepted the bytes | command target accepts any bytes |
| slice_partial | length disagrees with the contract | bug | section.rs:25 assert | the assert text has start and count | section run, 0 crashes |
| Session::push | process abort when the output buffer grows with no bound | bug | session.rs:250 restores the same buffer and session.rs:98 repeats | the 43-byte input contains {05+} and the search uses {5+} | command run, 1 crash. The artifact is in the tip |

tla: skip. No new state machine.
