# flags-load handoff

Branch: flags-load
Base: 5ed2540ea96d9627fcddbfe0ff8e64dd3c33fa29
Code tip: 072e1daf5a6972ff98034290976fba839c9d621c
This note is the next commit. It does not change the code.

FETCH of FLAGS, UID, or INTERNALDATE does not call get_blob.
SEARCH that needs only flags does not call get_blob.
FETCH of BODY, BODYSTRUCTURE, RFC822, or HEADER still reads the blob.
SEARCH TEXT still reads the blob.
The client text for a store failure stays `NO store`.
The store error kind stays until that reply is built.

Tests in crates/peekbox-imap/tests/read.rs:

- flags_fetch_skips_a_failed_blob_and_body_fetch_does_not
- a_good_blob_still_returns_body_header_and_rfc822
- flag_search_skips_the_blob_and_text_search_reads_it

Tests in crates/peekbox-imap/src/session/command.rs:

- select_keeps_the_store_kind_until_the_reply
- a_missing_manifest_keeps_that_kind_until_the_reply
- body_fetch_keeps_the_blob_error_kind_until_the_reply
- idle_keeps_the_store_kind_until_the_reply
- store_text_reads_the_kind_and_keeps_the_error

Before the fix, FETCH 1 (FLAGS UID INTERNALDATE) on a failed blob returned `A2 NO store`.
After the fix, that fetch returns the flags and does not call get_blob.
A BODY fetch on that mailbox still returns `A3 NO store`.

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-imap.

- rustcheck . --clippy passed. fmt, clippy, and the crate tests were ok.
- cargo clippy --offline --all-targets -- -D warnings -W clippy::pedantic passed.

The new tests passed. The other peekbox-imap tests passed.

BLOCKED: crates/peekbox/src/serve.rs still records a store failure from the text `NO store`.
This change does not edit that file.
The mailbox list error is still dropped in crates/peekbox-imap/src/names.rs.
This change does not edit that file.
