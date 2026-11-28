tip: 11228e457cf80ffe55893e4513ffeed1cd2b079a
verdict: NO-GO
model: A cargo-fuzz harness calls public IMAP functions. This change does not edit a library crate.
command calls Session::push, Session::poll_idle, parse_set, resolve_sequence, resolve_uids, and is_write.
section checks slice_partial against the same length rule. The wrapper slices stay in range.
literal sends one declared literal and the same raw bytes. A seed is a spec vector or the short transcript.
A generated libFuzzer file is not a seed. The command crash is an out-of-memory abort in Session::push, not a Rust panic.
The artifact stays in the tip.
direction: further. The calls match the public functions, but the tip stores generated corpus files as seeds.

| sev | cause | finding | evidence |
| P1 | breaks model | Parent 9347b208 adds 16074 files with a 40-digit hex name under fuzz/corpus. Tip 11228e45 keeps them. Those files are generated corpus, not seeds. The ignore file lists only target and coverage. Remove the hex-named files. Keep the 83 named seeds and the one OOM artifact. | fuzz/.gitignore:1 |

errors:
| failure point | error | expected or bug | handled at | context | test |
| set_policy | invalid policy | bug for retention 100 and pin 10 | common.rs:29 stops the process | expect text is policy | none. The recorded runs show init passed |
| JmapState::new | invalid token | bug for tokens e, m, c, and a | common.rs:30 stops the process | expect text is state | none. The recorded runs show init passed |
| commit_mailbox_list | bad row or readback | bug for the inbox row | common.rs:38 stops the process | expect text is list | none. The recorded runs show init passed |
| commit_mailbox | lock, size, or readback | bug for the one mail | common.rs:47 stops the process | expect text is mail | none. The recorded runs show init passed |
| non-UTF-8 bytes | from_utf8 fails | expected | command.rs:22 returns | push already accepted the bytes | command target accepts any bytes |
| slice_partial | length disagrees with the contract | bug | section.rs:25 assert | the assert text has start and count | section run, 0 crashes |
| Session::push | process abort when the output buffer grows with no bound | bug | session.rs:249 restores the same buffer and session.rs:98 repeats | the 43-byte input contains {05+} and the search uses {5+} | command run, 1 crash. The artifact is in the tip |

tla: skip. No new state machine.
