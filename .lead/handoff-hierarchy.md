# hierarchy handoff

Branch: hierarchy-e2e
Base: a8ad6ecd50c3ed6ffd25f2c71ae40aed0c5f4b45
Code tip: 22dfbd59fe11bf195994fefcd036f5dcf5a3e8be
This note is the next commit. It does not change the code.

LIST shows a child as Archive/2025.
The wire name is the parent chain joined by `/`.
A `/` inside one leaf becomes `_`.
The first id with a leaf keeps that leaf.
Each later sibling gets ` (2)`, then ` (3)`, in id order.
SELECT INBOX still opens the role inbox.
A mailbox with a child has `\HasChildren`.
A mailbox with no child has `\HasNoChildren`.
A role leaf has its RFC 6154 flag.
A null role has no special-use flag.
`caps()` adds `SPECIAL-USE`. It does not read a session.
Modified UTF-7 still encodes the finished wire name. `é` is `&AOk-`.

The LIST bytes still omit the flags.
`list_data` in `session/command.rs` sends an empty item list.
This change does not edit that file.

Tests in `crates/peekbox-imap/src/names.rs`:

- `list_shows_archive_2025_and_has_children`
- `each_role_has_its_special_use_attribute`
- `a_null_role_has_no_special_use_attribute`
- `list_star_returns_every_level_and_percent_returns_one`
- `a_slash_inside_one_leaf_becomes_an_underscore`
- `a_later_sibling_gets_a_number_in_id_order`
- `the_same_leaf_under_two_parents_stays_the_leaf`
- `a_child_keeps_the_account_prefix`
- `a_child_under_eacute_encodes_the_finished_name`
- `select_inbox_finds_the_role_when_it_has_a_parent`
- `a_missing_parent_does_not_add_a_level`
- `a_parent_cycle_still_returns_a_name`
- `caps_advertise_special_use_without_a_session`
- `the_later_id_with_the_same_leaf_gets_a_number`
- `the_smallest_id_keeps_the_leaf`

Taste grade: ok

Spine: name each mailbox from its parent chain. Number a repeated sibling leaf. Mark the child flag and the role.

Hot: none.

| file | isolate | perf | read | note |
| --- | --- | --- | --- | --- |
| names.rs | gold | ok | ok | The path walk copies each ancestor once per mailbox. |
| session.rs caps | gold | — | gold | One token. No session read. |

```
crates/peekbox-imap/src/names.rs
L0 account_boxes
L1   inbox_owner
L1   assign_leaves
L2     number_siblings core
L2     free_leaf
L1   wire_paths
L2     path_of core
L1   child_ids
L1   attributes
```

Leak: `session/command.rs:630` — isolate — `list_data` sends no child flag and no role flag.

Before the change, `rustcheck crates/peekbox-imap` failed 10 tests and passed 84.
After the change, `rustcheck crates/peekbox-imap --clippy` passed.
`rustcheck crates/peekbox` passed.
Pedantic clippy still fails in `fetch.rs` and `session/bytes.rs`. This change does not edit those files.

Do not land. Do not push.
