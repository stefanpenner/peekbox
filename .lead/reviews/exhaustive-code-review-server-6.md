tip: d6f5f44a3db34b6d8dc29b165bb346f67e897ea5
verdict: GO
model: A TLS socket starts in the gate. The gate checks LOGIN or AUTHENTICATE, then one session gets that user's account tokens. A plain socket stays not authenticated and has no accounts. Selected state holds one mailbox pin. Each command reads one snapshot. A write gets NO [READ-ONLY]. IDLE stays on the pin until DONE, or until the pin age ends the session.
direction: neutral. The tree keeps this model. INBOX is the role mailbox. A literal skip uses the header length. A present NUL or a bad internal date is NO store.

| sev | cause | finding | evidence |
| --- | --- | --- | --- |

errors:
| failure point | error | expected or bug | handled at | context | test |
| store read | Io, Missing, Conflict, Shrunk, LockBusy, UidCollision, Invalid | expected | command.rs no_store and idle_reply | static text store, kind kept in tests | session::command::tests |
| auth check | denied or secret_file | expected | gate.rs finish_auth | static authentication failed, no secret in the text | peekbox-auth login, plain, bearer |
| rejected literal | bad command or read-only write | expected | bytes.rs literal_reject | tag, BAD literal or NO [READ-ONLY], body length from the header | tests/read.rs and gate.rs tests |
| startup config or TLS | config, tls, bind, store | expected | main.rs and config.rs | static text, path and secret omitted on purpose | config.rs tests |

tla: skip. No TLC run. Gate phases are Command, Sasl, Done, and Logout. Session phases are NotAuth, Auth, Idle, and Logout. A write has no store transition.
