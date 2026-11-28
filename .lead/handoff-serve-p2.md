# serve-p2 handoff

Branch: serve-p2
Base: 0dbe2cb26bcdf603f0bd6cd88e43f047487661e7
Code tip: 09e6fc2e48412ef7fd05d98fc9e2c52bc9cb82ea
This file is the branch tip commit. Its parent is the code tip.

The TLS listener logs one accept error and accepts again.
The plain listener does the same.
The metrics listener still stops on one accept error.
That loop is in crates/peekbox/src/http.rs.
BLOCKED. This change does not edit that file.

note_store counts a server reply that ends with ` NO store`.
It does not count that text inside a message literal.

Each full command in one chunk gets a duration.
A command that ends in a later chunk gets a duration too.
Each command in that push gets the same duration.

The store read still uses one std thread.
The store call blocks.
A Tokio context makes that call panic.
The store trait is unchanged.

Tests in crates/peekbox/src/serve.rs:
- one_accept_error_does_not_stop_the_listener
- stop_ends_the_accept_loop
- push_records_each_pipelined_command
- push_records_a_split_command
- note_store_ignores_a_body_line
- note_store_counts_a_server_reply
- note_store_counts_a_reply_after_a_body
- store_work_can_block_on

Commands, from crates/peekbox, with CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target and rustup run 1.98:
- rustcheck --clippy
- cargo clippy --all-targets -- -D warnings -W clippy::pedantic

rustcheck result: PASS fmt ok · clippy ok · test ok
Pedantic clippy result: clean
The old server tests passed in that rustcheck run.
