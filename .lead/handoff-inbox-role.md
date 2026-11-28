# inbox-role handoff

Branch: inbox-role
Base: bc78952b2d4b9bd3bfa41b387a1d03dcf8bbb43c
Code tip: 3b2178f9e1f752c4eb272a3c7723ae136f85113c
This note is the next commit. It does not change the code.

SELECT INBOX opens the mailbox whose role is inbox.
A mailbox that is only named INBOX does not win.
LIST shows that role mailbox as the one INBOX row.
SELECT Real opens that same role mailbox.
The other mailbox uses its id as the name a client can select.
SELECT of that id opens the named mailbox.

One mailbox named Inbox and no role is the INBOX mailbox.
LIST shows INBOX. SELECT INBOX opens that mailbox.
Two mailboxes named Inbox and no role are not INBOX rows.
SELECT INBOX returns no mailbox.
Each of those mailboxes uses its id as a selectable name.

LIST inbox matches the role inbox in any ASCII case.
Sent stays case sensitive.

Tests in crates/peekbox-imap/src/session/command.rs:

- select_inbox_opens_the_role_not_a_mailbox_named_inbox
- select_inbox_opens_the_only_mailbox_named_inbox
- list_hides_inbox_when_two_named_inboxes_have_no_role

The old test list_matches_inbox_in_any_ascii_case passed.

Before the fix, SELECT INBOX returned the body OTHER-MAIL.
The tagged line was A2 OK fetch.
A mailbox named Inbox and no role returned A2 NO no mailbox.
After the fix, SELECT INBOX returns the body ROLE-MAIL.
SELECT Real returns ROLE-MAIL.
LIST shows one INBOX row.
SELECT a returns OTHER-MAIL.
The named Inbox mailbox returns NAMED-MAIL.

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-imap.

- rustcheck --clippy . passed. fmt, clippy, and the crate tests were ok.
- cargo clippy --all-targets -- -D warnings -W clippy::pedantic passed.

The new tests passed. The other peekbox-imap tests passed.
