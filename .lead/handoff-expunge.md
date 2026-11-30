# expunge handoff

Branch: expunge-e2e
Tip: eda140fdd7aeb85ed9bac8ccba228796d7f4aa2e
Base: ff524e85a0217f72311de9622ecd246e972c9f0c
This note is the next commit. It does not change the code.

SELECT stores the uid order on Selected.
NOOP and IDLE send EXPUNGE when the next view lacks a stored uid.
The sequence is the old sequence.
Each later EXPUNGE uses the sequence in the set that remains.
A uid that stays keeps that uid.
A new uid still sends EXISTS.
The reply does not send UIDNEXT.
A client EXPUNGE command still returns NO [READ-ONLY].
An empty open view stays the pin error. The shrunk-pin test still returns NO store.

`docs/IMAP.md` says NOOP and IDLE send EXPUNGE when a uid leaves.
They send EXISTS when the count grows.
CLOSE and UNSELECT still do not expunge.

Test:

- session::command::tests::a_departed_message_is_expunge_for_its_old_sequence
- session::command::tests::the_second_expunge_uses_the_sequence_that_remains

Before the fix, NOOP returned `A2 NO store`.
After the fix, NOOP and IDLE each send `* 1 EXPUNGE`.
FETCH 1 UID returns the second uid.
The next NOOP does not send EXPUNGE again.
Two uids leave and one uid stays.
The lines are `* 1 EXPUNGE` and then `* 2 EXPUNGE`.
The second sequence is the sequence in the set that remains.

Command: rustcheck crates/peekbox-imap --clippy
Result: PASS. fmt, clippy, and the crate tests were ok.
The two-uid test passed on the current code. Production code did not change.
Toolchain: rustc 1.98.1. CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.

## Taste

Spine: SELECT stores the uid order. The next view sends EXPUNGE for a missing uid and EXISTS for a new uid.
Hot: none.

| file | isolate | perf | read | note |
|---|---|---|---|---|
| crates/peekbox-imap/src/session/command.rs | gold | ok | gold | A pin shrink reads the mailbox again. |
| crates/peekbox-imap/src/session.rs | gold | — | ok | Selected stores the uid order. |

```
crates/peekbox-imap/src/session/command.rs
L0 exists_bytes
L1   next_view
L2     mail::load_view
L2     view_after_shrink
L3       mail::load_view
L1   uids_match
L1   uid_change core
L1   keep_view
```

No fail mark.
Limit: the last message does not send EXPUNGE. An empty open view returns NO store.
