tip: e5084a500af2ea438a4dd6d28a296c94e30fbad8
verdict: GO
model: The session and the login gate each own one buffer and one discard count. push adds client bytes and calls step until Need. A literal header at the end of the buffer is LiteralFound. literal_header_end finds `{n}` or `{n+}` with leading zeros, and `{15+}` is not length 5. Sync keeps the bytes after the header. Non-sync with a short body sets discard, and a write returns NO read-only. A miss with a newline returns one tagged BAD and keeps the rest. A miss with no newline returns Need.
direction: closer. `{05+}` and `{5+}` share that path in the session and the gate. The old padded branch is gone. A miss no longer returns Out with the same buffer.

| sev | cause | finding | evidence |

errors:
| failure point | error | expected or bug | handled at | context | test |
| literal_header_end returns none | header not found | expected | session.rs:272 and gate.rs:302 | the tag is in the BAD line | read.rs:286 fails when `{05+}` does not discard |
| miss with no newline | line has no end | expected | session.rs:274 and gate.rs:304 return Need | the same buffer is restored and the step is not Out | none. A codec LiteralFound includes CRLF |
| non-sync short body | body is not in the buffer yet | expected | session.rs:259 and gate.rs:288 set discard | the length is the discard count | read.rs:286 and gate.rs:602 fail if discard is skipped |
| write literal | APPEND or another write | expected | session.rs:265 and gate.rs:295 | the tag and READ-ONLY | read.rs:295 and gate.rs:610 |

tla: skip. One session buffer, not a new shared state machine.
