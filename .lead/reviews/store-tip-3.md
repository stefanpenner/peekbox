tip: dd4597be095c23a3f52e03ea535e6d6efe37e2a6
verdict: GO
tests: 42 passed, 0 failed
model: A delta has no jmap_state field. Null is not an absent field. A snapshot and a confirm still carry the four tokens.
direction: closer. The list parser and the contact parser now reject null. An absent field still parses as no state.

| old finding | status | evidence |
| A delta with `jmap_state` null is invalid. | closed | `catalog.rs:931` rejects null. `catalog.rs:1002` expects an error for a list delta and a contact delta. `catalog.rs:1006` expects an absent field to parse with no state. Probe: the same list delta is not the tip. The row set is empty. |

errors:
| failure point | error | expected or bug | handled at | context | test |
| list or contact `jmap_state` null | invalid JSON | expected | `parse_list` and `parse_contact` return the error | the detail is "null jmap_state" | `a_null_jmap_state_on_a_delta_is_invalid` |

tla: skip. This check is a parser rule. It does not add a state or a transition.
