# C9 handoff

Branch: c9
Base: f729e9a42a30967e75efb8ca15b5480e869350fe
Change: 26f5f512af32674b16c4e98e43a2812263ec0e77
The branch tip is the child of the change. That child only updates this file.

The byte loop is in session/bytes.rs. The command replies are in session/command.rs. gate.rs calls literal_reject. Each library crate has #![warn(missing_docs)].

rustcheck --clippy passed in peekbox-imap, peekbox, peekbox-store, peekbox-auth, and peekbox-metrics.
cargo clippy --all-targets -- -D warnings -W clippy::pedantic passed in each of those crates.

The grade is gold. There is no fail mark. This split has no leak.

| file | isolate | perf | read | note |
| session.rs | gold | gold | gold | greeting, push, poll, and serve |
| bytes.rs | gold | gold | — | step is the byte loop |
| command.rs | gold | gold | gold | dispatch, run, and the replies |
| gate.rs | gold | gold | gold | calls literal_reject |

Spine: accept bytes, step one command, and answer from one snapshot.
Hot function: step.

```
crates/peekbox-imap/src/session.rs
L0 push
L1   step core
```

```
crates/peekbox-imap/src/session.rs
L0 poll_idle
L1   exists_result core
```

```
crates/peekbox-imap/src/session/command.rs
L0 dispatch
L1   run core
```

```
crates/peekbox-imap/src/session/bytes.rs
L0 step core
```

```
crates/peekbox/src/gate.rs
L0 push
L1   step
L2     step_command
L3       dispatch core
L3       reject_literal
L4         literal_reject core
```

A Step out makes progress. {05+} uses the same path as {5+}. {15+} does not match length 5. A sync literal keeps the next command. A write literal returns NO [READ-ONLY] read-only. A miss with a newline returns one BAD and keeps the bytes after that line. A miss with no newline returns Need.

fetch.rs and serve.rs were not edited.
No real key, password, or token is in the commit.
