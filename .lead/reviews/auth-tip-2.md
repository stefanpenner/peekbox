tip: 8a660073d7a4e8573b85ea998886bc3e7ff9a905
verdict: GO
run 1: 27 passed, 0 failed
run 2: 27 passed, 0 failed
model: The fake server owns the test HTTP socket. It must read the full POST body before the reply. A reply and a close before that read resets the socket. The check then returns denied for a good token. The product check is unchanged.
direction: closer. The fake reads the POST body before the reply. A lowercase content-length is not an empty body.

findings: none

errors:
| failure point | error | expected or bug | handled at | context | test |
| short POST body on the fake | no reply | expected | `Fake::spawn` | reply only when `complete` is true | `request_waits_for_the_body` |
| client reset or timeout | authentication failed | expected | `post` | static text, no token and no secret | bearer tests under the default thread count |

tla: skip. This is a test fake. It is not a product state machine.
