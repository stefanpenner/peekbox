tip: 16a55eea9c2def3db2fb64ef46b4933cf8048295
verdict: NO-GO
model: The server is read-only IMAP. The client sends LOGIN, LIST, SELECT, FETCH, UID SEARCH, and IDLE.
The store owns the mailbox snapshot. The session owns the phase.
LIST names INBOX. FETCH returns the mailbox uid and the header fields. BODY.PEEK does not set \Seen.
UID SEARCH ALL returns that uid. IDLE sends + idling. DONE ends IDLE.
A write gets NO [READ-ONLY].
direction: closer. The client script sends that read path. The test does not check the header bytes.

| sev | cause | finding | evidence |
| P1 | other | The test still passes when the header fetch is removed from the FETCH command. The asserts check the uid and the absence of \Seen only. | `crates/peekbox/tests/server.rs:80` sends `BODY.PEEK[HEADER.FIELDS (FROM DATE)]`. Lines 101-106 do not require `From: Ada <ada@example.com>` or the section name. `A5 OK` still arrives for `FETCH 1 (FLAGS UID RFC822.SIZE)`. |

errors: none. The change adds no server failure point. The test assert fails on a missing tag, a missing uid, or a missing search hit.

tla: skip. The change is one client script and one handoff. It adds no shared state.
