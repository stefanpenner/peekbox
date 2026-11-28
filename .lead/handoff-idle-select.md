# idle-select handoff

Branch: idle-select
Base: a2032f1f14026af8de4a07ac8217b51b87ca2b79
Code tip: b0bc3a48e3d57cb4c32a9cb3b416afc2c9c555e0
This note is the next commit. It does not change the code.

IDLE with no selected mailbox returns `BAD not selected`.
The session does not enter Idle.
LIST matches the INBOX row in any ASCII case.
Other mailbox names stay case sensitive.
The keyword Seen does not match the system flag `\Seen`.
A BODY fetch reads a blob only for a message in the sequence set.
FLAGS does not call `get_blob`.
The client text for a store failure stays `NO store`.

Tests:

- mail::tests::has_flag_keeps_a_keyword_apart_from_a_system_flag
- session::command::tests::idle_without_a_selected_mailbox_is_bad
- session::command::tests::list_matches_inbox_in_any_ascii_case
- session::command::tests::list_folds_only_the_inbox_leaf
- session::command::tests::search_seen_does_not_match_keyword_seen
- session::command::tests::body_fetch_reads_a_blob_only_inside_the_sequence_set

Before the fix, IDLE with no mailbox returned `+ idling`.
LIST `inbox` did not list the INBOX row.
SEARCH SEEN returned sequences 1 and 2.
FETCH 2 BODY[] read 3 blobs.

After the fix, IDLE returns `BAD not selected`.
LIST `inbox` lists INBOX. LIST `sent` does not list Sent.
SEARCH SEEN returns sequence 1. SEARCH KEYWORD Seen returns sequence 2.
FETCH 2 BODY[] reads 1 blob. FETCH 1:3 FLAGS reads 0 blobs.

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-imap.

- rustcheck crates/peekbox-imap --clippy passed. fmt, clippy, and the crate tests were ok.
- cargo clippy --manifest-path crates/peekbox-imap/Cargo.toml --all-targets -- -D warnings -W clippy::pedantic passed.

The new tests passed. The other peekbox-imap tests passed.
