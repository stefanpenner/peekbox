GO afaf2e1451a06b38b93c1656c7af7a24588062b2

tip: afaf2e1451a06b38b93c1656c7af7a24588062b2
verdict: GO
model: The server reads the Garage bucket. A list document or a contact document is visible only when another document names its seq. A document with no child is not visible. The object stays in the store. The next commit does not copy its rows. A confirmed snapshot that omits an id still keeps that id and marks a fork. The mail chain tip is unchanged.
direction: closer. The list reader now follows the confirm rule. Mail already skipped a manifest with no child.

| sev | cause | finding | evidence |
| P2 | other | The tip commit only records the handoff. The code commit is `4eb2e0e2`. | `.lead/handoff-list-confirm.md:6` `afaf2e1451a06b38b93c1656c7af7a24588062b2` |
| P3 | other | The test names still say the crashed rows stay visible. The assertions keep `in` and `c` only. | `crates/peekbox-store/src/catalog.rs:1429` `crates/peekbox-store/src/catalog.rs:1588` |

errors:
| failure point | error | expected or bug | handled at | context | test |
| list confirm PUT | io | expected | `commit_mailbox_list` returns Err. `project` skips the data document. | The list prefix still holds 3 objects. The reader shows `in` and not `sent`. | `a_crash_before_confirm_stays_visible` |
| contact confirm PUT | io | expected | `commit_contacts` returns Err. The next `project` skips the orphan. | The prefix holds 3 objects after the failure and 5 after the next commit. The next body has `c` and not `d`. | `a_crashed_contact_stays_visible` |

tla: skip. TLC did not run in this review.
