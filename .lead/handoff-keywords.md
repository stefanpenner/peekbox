# keywords handoff

Branch: keywords-e2e
Base: a8ad6ecd50c3ed6ffd25f2c71ae40aed0c5f4b45
Code tip: 32c8dd3c000d6abf5bb8e936b457788e32eb1e1d
Map tip: 523a9bdfe7d10562494d9ab0550e3a834a7b4b86
Branch tip: ef6b2c0963852a192a64e118167168296a45888b
This note is the next commit. It does not change the code.

`$seen` becomes `\Seen`. `$flagged` becomes `\Flagged`. `$answered` becomes `\Answered`. `$draft` becomes `\Draft`.
`$label1` stays `$label1`. `$Forwarded` stays `$Forwarded`.
A keyword `Seen` stays `Seen`.
A valid IMAP atom of at most 64 bytes stays. `check_shape` accepts that keyword.
A keyword of 65 bytes does not pass `check_shape`.
`a+b` passes `valid_flag`. A system flag keeps the old length rule.
Any other keyword is dropped. `map_keywords` reports the drop count.
`normalize_flags` calls `map_keywords`.
A flag that already starts with `\` still uses `valid_flag`. `\Recent` is still an error.
`UIDNEXT` is unchanged.
The mailbox cache is unchanged.
`PERMANENTFLAGS` stays empty. This change does not edit `session/command.rs`.

Tests in crates/peekbox-store/src/keywords.rs:

- system_keywords_become_imap_flags
- label_and_forwarded_stay
- bare_seen_is_not_the_seen_flag
- an_invalid_keyword_is_dropped_and_counted
- a_keyword_of_64_bytes_stays
- a_keyword_longer_than_64_bytes_is_dropped
- a_leading_backslash_is_dropped
- plus_stays_because_it_is_an_imap_atom

Tests in crates/peekbox-store/src/merge.rs:

- jmap_keywords_become_imap_flags
- a_dropped_keyword_keeps_uidnext
- a_64_byte_keyword_is_stored

Tests in crates/peekbox-store/src/manifest.rs:

- a_keyword_of_64_bytes_passes_check_shape

Before the map, `$seen` stayed `$seen`.
`bad flag` returned an invalid flag.
After the map, `$seen` is stored as `\Seen`.
`bad flag` is dropped.
`uidnext` stays 2 on that update.

Commands use toolchain 1.98.1 and CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox-store.

- rustcheck . --clippy passed. fmt, clippy, and the crate tests were ok.

Taste grade: ok.

Spine: map each keyword, then store the flags.
Hot: none.

| file | isolate | perf | read | note |
| crates/peekbox-store/src/keywords.rs | gold | gold | gold | The map is the keyword policy. |
| crates/peekbox-store/src/merge.rs | gold | ok | gold | One clone of the keyword list before the map. |

```
crates/peekbox-store/src/keywords.rs
L0 map_keywords
L1   stored_flag core
```

```
crates/peekbox-store/src/merge.rs
L0 merge
L1   normalize_flags
L2     map_keywords core
```

`valid_flag` accepts a keyword of 64 bytes. A keyword of 65 bytes fails.
A system flag still uses the old rule. `\Recent` stays rejected.

Leak: crates/peekbox-store/src/manifest.rs:313 — isolate — `is_keyword_atom` copies the map atom rule. `keywords.rs` still has that rule. This change does not edit `keywords.rs`.

`docs/STORAGE.md` now gives a keyword as 1 to 64 IMAP atom bytes. The system-flag half is unchanged. `\Recent` stays an error in that file.
