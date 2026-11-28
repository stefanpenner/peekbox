# serve-p2 handoff

Branch: serve-p2
Base: 5755b4d4e3563edb059d3ffd8ff671a52f5b1fb4
Code tip: e581557794277c21243d6c3d16b40e2f5a3cde1a
This file is the branch tip commit. Its parent is the code tip.

The TLS listener logs one accept error and accepts again.
The plain listener does the same.
The metrics listener logs one accept error and accepts again.

note_store counts a server reply that ends with ` NO store`.
It does not count that text inside a message literal.

The session reports each command name that push handled.
serve.rs uses that list for the duration.
CommandSpan is gone.
Each full command in one chunk gets a duration.
A command that ends in a later chunk gets a duration too.
Each command in that push gets the same duration.
A literal body over 128KB does not name the next command.

The store read still uses one std thread.
The store call blocks.
A Tokio context makes that call panic.
The store trait is unchanged.

Tests in crates/peekbox/src/http.rs:
- one_accept_error_does_not_stop_the_metrics_listener

Tests in crates/peekbox/src/serve.rs:
- one_accept_error_does_not_stop_the_listener
- stop_ends_the_accept_loop
- push_records_each_pipelined_command
- push_records_a_split_command
- a_large_literal_does_not_rename_the_next_command
- note_store_ignores_a_body_line
- note_store_counts_a_server_reply
- note_store_counts_a_reply_after_a_body
- store_work_can_block_on

Commands, with CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target and rustc 1.98.1:
- rustcheck --clippy in crates/peekbox
- rustcheck --clippy in crates/peekbox-imap
- cargo clippy --all-targets -- -D warnings -W clippy::pedantic in both crates

rustcheck result: PASS fmt ok · clippy ok · test ok
Pedantic clippy result: clean
The accept tests passed in that peekbox rustcheck run.
