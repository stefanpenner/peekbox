tip: c3bf3a06c1200628b03b2339188156bef246a7a7
verdict: GO
model: `angle_name` splits a display name from an addr-spec. The addr-spec starts at `<`. It ends at the first `>` after that `<`. No `>` after `<` means there is no address. The function must not panic. FETCH ENVELOPE uses that result for one address.
direction: closer. The slice now starts after `<`. A `>` in the name is on that same path. The old panic is gone.

| sev | cause | finding | evidence |

errors:
| failure point | error | expected or bug | handled at | context | test |
| no `<` in the address text | the whole text is the spec | expected | `angle_name` returns `Some` | the name is empty | the old envelope test still matches `ada` |
| no `>` after `<` | the address is absent | expected | `body.rs:284` returns `None`. `one_address` returns none | FETCH stays `OK`. The open tail is not the host | `read.rs:96` requires `A3 OK` and rejects `b.com`. Restore the first-`>` search and this FETCH panics |
| `>` after `<` | the spec is the bytes between the marks | expected | `body.rs:284` adds the suffix index to `start + 1` | `end` is at least `start + 1` and it stays inside the text | `read.rs:93` requires `("a>b" NIL "a" "b.com")`. A search that stops at the first `>` does not produce that text |

tla: skip. One address slice. TLC was not run.
