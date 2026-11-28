tip: ab2f2b041c90243a9da3b3f07e1ad5a0f21a16e3
verdict: GO
model: A session owns the phase, the buffer, the discard count, and one mailbox pin. One step reads the buffer and returns Need or Out. literal_reject is the only literal rule. The session and the gate call that rule. A command handler does not read bytes. It answers from one store snapshot. An Out step makes progress.
direction: closer. The byte loop is in bytes.rs. The gate calls literal_reject and does not match LiteralMode.

| sev | cause | finding | evidence |

p0: none
p1: none

errors:
| failure point | error | expected or bug | handled at | context | test |
| sync literal | the next command is already in the buffer | expected | `bytes.rs:172` keeps the tail and sets discard to 0 | the tag reply is BAD or NO. The next command stays | `read.rs:297` |
| non-sync body is short | the body bytes are not here yet | expected | `bytes.rs:174` sets discard to the rest of the length | the buffer is cleared. The next push drops those bytes | `read.rs:313` and `gate.rs:573` |
| write literal | the command would change the mailbox | expected | `bytes.rs:179` returns ReadOnly | the reply is NO [READ-ONLY] read-only | `read.rs:326` and `gate.rs:588` |
| padded header | `{05+}` has length 5 | expected | `bytes.rs:225` reads the whole number | `{15+}` is not length 5 | `bytes.rs:251` |
| header missing, no newline | the line is not complete | expected | `bytes.rs:187` returns Need | the same buffer stays | no direct test. The old branch is unchanged |
| header missing, line ends | the literal header is not in the line | expected | `bytes.rs:190` returns Bad and keeps the tail | one BAD. Bytes after that line stay | no direct test. The old branch is unchanged |
| store read on a command | the store returns an error | expected | `command.rs` replies NO store | the cause is `()`. This move did not change that | `read.rs` idle store test |

tla: skip. The brief says skip. This change moves the step. It does not add a state.

grade: no fail mark. The split has no leak. command.rs perf is ok.

| file | isolate | perf | read | note |
| crates/peekbox-imap/src/session.rs | gold | gold | gold | greeting, push, poll, and serve |
| crates/peekbox-imap/src/session/bytes.rs | gold | gold | — | step is the byte loop |
| crates/peekbox-imap/src/session/command.rs | gold | ok | gold | FETCH still loads every blob. Old path. |
| crates/peekbox/src/gate.rs | gold | gold | gold | calls literal_reject |

```
crates/peekbox-imap/src/session.rs
L0 push
L1   step core
```

notes:
- `command.rs:269` calls `load_mails`. A FLAGS fetch still loads every blob. This path is old. It is not the split.
- `serve.rs:388` is not in this change. One thread does the store work and the socket waits.
