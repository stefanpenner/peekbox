tip: f729e9a42a30967e75efb8ca15b5480e869350fe
verdict: GO
model: The server is read-only IMAP. The client sends LOGIN, LIST, SELECT, FETCH, UID SEARCH, and IDLE.
The store owns the mailbox snapshot. The session owns the phase.
LIST names INBOX. FETCH returns the mailbox uid and the From header. BODY.PEEK does not set \Seen.
UID SEARCH ALL returns that uid. IDLE sends + idling. DONE ends IDLE.
A write gets NO [READ-ONLY].
direction: closer. The old gap is closed. The From line is in the reply only when the header fetch runs. The server code is unchanged.

| sev | cause | finding | evidence |

errors: none. The change adds no server failure point. The new assert fails when the From line is absent.

tla: skip. The change is one assert and one handoff line. It adds no shared state.
