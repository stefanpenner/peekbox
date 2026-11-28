# search-hits handoff

Branch: search-hits
Base: 5c323decacc71aedbe4968de146ab6a37b4bd894
Code tip: cd7d0a5ce7aa69f4814f5652f24abb411ec522ac
This note is the next commit. It does not change the code.

A SEARCH resolves each sequence set once.
A SEARCH resolves each UID set once.
The mailbox UID list is built once.
The hit list stays the same.

SEARCH SEEN matches \Seen.
SEARCH SEEN does not match the keyword Seen.

Tests in crates/peekbox-imap/src/search.rs:

- sequence_and_uid_sets_keep_the_same_hits
- seen_matches_the_system_flag_not_the_keyword

The test search_seen_does_not_match_keyword_seen in crates/peekbox-imap/src/session/command.rs passed.
The test search_matches_flags_text_dates_and_charset in crates/peekbox-imap/tests/read.rs passed.

Before the fix, in_seqs resolved the set for every message.
Before the fix, in_uids copied every UID for every message.
After the fix, resolve_sets resolves each set once.

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-imap.

- rustcheck . --clippy passed. fmt, clippy, and the crate tests were ok.
- cargo clippy --offline --all-targets -- -D warnings -W clippy::pedantic passed.

The new tests passed. The other peekbox-imap tests passed.
