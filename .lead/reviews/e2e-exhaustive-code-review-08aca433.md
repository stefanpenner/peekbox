NO-GO 08aca4337e223069cdbfff2a487e30d252dba2bd

tip: 08aca4337e223069cdbfff2a487e30d252dba2bd
verdict: NO-GO
model: Peekbox reads a Garage bucket that jhoard writes. The server does not write. A mail view takes its ids from the chain tip. An id the tip omits leaves the folder. A data manifest with no child is not visible. The mailbox list and the contacts use that same confirm rule. A real omit is not a pin error. A cache hit is not a Garage sample.
direction: further. The list and contact projector shows rows from a document that has no child. The mail view does not.

| sev | cause | finding | evidence |
| P1 | breaks model | A failed confirm still adds mailbox rows and contact rows. `union_rows` copies every node that is not a losing sibling. A data document with no child is not confirmed and is not on the walk. `commit_mailbox_list` returns an error, and `LIST` still shows `sent`. The next contact commit stores rejected id `d`. Skip a list or contact document that has no child when a confirmed document exists. Do not merge those rows into the next commit. Change the two tests. | `crates/peekbox-store/src/catalog.rs:786` `crates/peekbox-store/src/catalog.rs:1439` `crates/peekbox-store/src/catalog.rs:1618` `crates/peekbox-imap/src/names.rs:55` `docs/STORAGE.md:153` |

errors:
| failure point | error | expected or bug | handled at | context | test |
| mailbox list confirm PUT | io | expected | `commit_mailbox_list` returns Err | the data object remains and the reader shows its rows | `a_crash_before_confirm_stays_visible` expects `sent` |
| contact confirm PUT | io | expected | `commit_contacts` returns Err | the next empty commit stores the rejected id | `a_crashed_contact_stays_visible` expects `d` |

tla: skip. TLC did not run in this review.
