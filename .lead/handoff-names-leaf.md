# names-leaf handoff

Branch: names-leaf
Base: 037b2ff60ffd308d3673229b02245695451595b2
Code tip: f3cb4e189fd9ef5dca685090dbfe00fed115bdb0
This note is the next commit. It does not change the code.

The first row keeps the leaf Sent.
A later row with that same leaf gets free_leaf.
A name that is used once stays that name.
Sent and sent are different leaves.
SELECT INBOX still opens the mailbox whose role is inbox.
A mailbox that is only named INBOX does not win over the role.
Two mailboxes named Inbox and no role are not INBOX rows.
One mailbox named Inbox and no role is the INBOX mailbox.
The role inbox does not take the Sent leaf from a later row.

Tests in crates/peekbox-imap/src/names.rs:

- the_second_row_with_the_same_leaf_gets_free_leaf
- a_later_row_whose_id_is_the_taken_leaf_gets_dashes
- a_name_used_once_stays_that_name
- sent_and_lower_sent_are_different_leaves
- the_role_inbox_does_not_take_the_sent_leaf
- a_mailbox_named_inbox_does_not_win_over_the_role
- one_mailbox_named_inbox_is_the_inbox
- two_mailboxes_named_inbox_are_not_both_inbox
- duplicate_leaves_keep_the_account_prefix

Before the fix, two rows named Sent both used the wire name Sent.
find of s2 returned no row.
After the fix, the first wire name is Sent.
The second wire name is s2 when that id is free.
find of Sent returns the first row.
find of s2 returns the second row.
When the second id is Sent and Sent- is already a name, the free leaf is Sent--.

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-imap.

- rustcheck --clippy . passed. fmt, clippy, and the crate tests were ok.
- cargo clippy --offline --all-targets -- -D warnings -W clippy::pedantic passed.

The new tests passed. The other peekbox-imap tests passed.
