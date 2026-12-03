# list confirm handoff

Branch: list-confirm-e2e
Base: 08aca4337e223069cdbfff2a487e30d252dba2bd
Code commit: 4eb2e0e2a0917c653fa74ea076cbf7eb7d760de2
This note is the next commit. It does not change the code.

Do not land this branch.
Do not push this branch.

## Behavior

`project` keeps a list document or a contact document only when a child names its seq.
A document with no child is not visible.
An empty confirmed set yields an empty row set.
A failed confirm leaves the data object in the store.
The reader does not show its rows.
The next commit does not copy those rows.
The repair does not delete the orphan.

A confirmed list still shows its rows.
A rename still shows the new name.
`an_older_id_stays_when_a_snapshot_omits_it` still keeps the omitted id.
That snapshot has a child.
The omit stays a fork.

## Tests

- `catalog::tests::a_crash_before_confirm_stays_visible`
- `catalog::tests::a_crashed_contact_stays_visible`

Before this repair, the list view contained `sent` after the confirm failed.
`in` stayed.
After this repair, `sent` is absent.
`in` stays.
The list prefix still holds 3 objects.

Before this repair, the next contact body contained `c` and `d`.
After this repair, the next body contains `c` only.
`d` is absent.
The contact prefix holds 3 objects after the failed confirm.
It holds 5 objects after the next commit.

## Proof

The rustc is 1.98.1.
`RUSTC` is `/Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc`.
`CARGO_TARGET_DIR` is `/Users/stef/.cache/cargo-target`.

`rustcheck --clippy crates/peekbox-store` passed.
The output was `PASS  fmt ok · clippy ok · test ok (crates/peekbox-store)`.

TLC did not run.

This branch is not pushed.
