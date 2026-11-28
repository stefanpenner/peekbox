tip: fe964b239f0eb7680dd22aeb72aca9959855190f
verdict: NO-GO
model: The session owns one buffer, one discard count, and one phase. push adds client bytes and calls step until Need. A literal header at the end of the buffer is LiteralFound, and take_literal rejects it. Sync keeps the bytes after the header. Non-sync with a short body sets discard so the body is not a command. Step::Out must shorten the buffer, raise discard, or change the phase. A miss returns one tagged BAD and keeps the bytes after the line, or returns Need when there is no newline. {05+} is length 5 and must use the same path as {5+}.
direction: further. The miss path stops the loop. The short padded branch is a path that {5+} does not take.

| sev | cause | finding | evidence |
| P0 | breaks model | A short padded non-sync header does not set discard and does not check the write rule. {5+} sets discard and can return NO read-only. The next body is parsed as a command. Delete the padded check. Every header of that length must use the sync, discard, or keep path. | crates/peekbox-imap/src/session.rs:255. Push `A1 SEARCH TEXT {05+}\r\n`, then `helloA3 NOOP\r\n`. have is 0 and need is 5, so discard stays 0 and the second push does not return `A3 OK`. The same pushes with `{5+}` set discard to 5 at session.rs:262 and return `A3 OK`. read.rs:285 requires `A3 OK` only for the padded form. `APPEND {05+}` also skips prefix_is_write and returns BAD, not NO read-only. |
| P2 | other | The login gate still returns Out and restores the same buffer when the header search misses. {05+} can still grow that output with no bound. | crates/peekbox/src/gate.rs:280 |

errors:
| failure point | error | expected or bug | handled at | context | test |
| literal_at returns none | header not found | expected | session.rs:276 | the tag is in the BAD line. There is no offset | no push test. A current codec header is a hit |
| miss with no newline | input has no line end | expected | session.rs:278 returns Need | the same buffer is restored | none. A codec LiteralFound includes CRLF |
| padded, short, non-sync | handled as a miss | bug | session.rs:255 | discard stays 0 and prefix_is_write is skipped | read.rs:285 expects A3 OK on this path |

tla: skip. One session buffer, not a new shared state machine.
