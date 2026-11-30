# ready handoff

Branch: ready-e2e
Base: c8a6665efee34d47269758645199f48e1d6b525a
Tip: 4c6474a653f0b0af197c7ec9cd89c8ec34eeccb1
This file is the branch tip commit. Its parent is the tip above.

`peekbox_store_up` stays 0 until IMAP auth and one mailbox list both succeed. It stays 1 after that. A failed auth does not set it. A failed mailbox list does not set it. `GET /readyz` returns 503 before that and 200 after. `GET /livez` returns 200 and does not read the store. `GET /metrics` still returns the registry text. That text contains `peekbox_store_up`.

main.rs is unchanged. `serve` already passes `Metrics` into the metrics listener.

Tests:
- store_up_is_zero_until_auth_and_one_list
- readyz_is_503_until_auth_and_one_list
- livez_is_200_before_the_store_is_up
- a_denied_auth_does_not_raise_store_up
- auth_without_a_list_leaves_store_up_at_zero
- a_list_without_auth_leaves_store_up_at_zero
- a_failed_list_does_not_raise_store_up
- a_later_list_error_keeps_store_up_at_one

Test command: rustcheck crates/peekbox-metrics --clippy
Result: PASS fmt ok · clippy ok · test ok

Test command: rustcheck crates/peekbox --clippy
Result: PASS fmt ok · clippy ok · test ok

Code-taste grade: gold
Fail marks: none

Spine: auth and one list publish the gauge. The listener answers /readyz from that gauge. /livez returns a fixed body.

Hot files: none

| file | isolate | perf | read | note |
| crates/peekbox-metrics/src/lib.rs | gold | gold | gold | two latches publish the gauge |
| crates/peekbox/src/http.rs | gold | gold | gold | /livez builds a fixed body |
| crates/peekbox/src/serve.rs | gold | gold | gold | only a successful auth records the latch |
| crates/peekbox/src/store.rs | gold | gold | gold | only a successful list records the latch |

```
crates/peekbox-metrics/src/lib.rs
L0 note_auth_ok
L1   publish_store_up core
L0 note_mailbox_list
L1   publish_store_up core

crates/peekbox/src/http.rs
L0 one
L1   route core
L1   ready_response
L2     plain core
L1   live_response
L2     plain core

crates/peekbox/src/serve.rs
L0 apply
L1   note_auth_ok core

crates/peekbox/src/store.rs
L0 load_mailbox_list
L1   note_mailbox_list core
```

Leaks: none
