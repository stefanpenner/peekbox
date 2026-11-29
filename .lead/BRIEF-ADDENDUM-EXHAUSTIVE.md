# Addendum: exhaustive final review (Stefan, Nov 28 2026)

Stefan asked whether the build passed exhaustive /code-review and /code-taste. The delta reviews are not enough.
On the current tip, run:
1. A fresh, exhaustive `code-review` of the WHOLE tree (every file in src, crates, tests, fuzz, spec glue, Dockerfile, CI). Do not inherit prior verdicts.
2. A fresh, exhaustive `code-taste` grade of every file. Do not write "unchanged files keep the prior grade". Fix every leak and fail until each file is gold or ok, with a written reason for any ok.
3. A `hostile-input` pass on the whole tree.
Fix every P0, P1, and P2 finding, then re-run the whole-tree reviews until both are GO with no leak marks. Keep every other check green (tests, fuzz, TLA+, Lean, clippy, fmt). Record the reviews as `.lead/reviews/exhaustive-*.md`.
When done, write DONE-EXHAUSTIVE in PROGRESS.md with the review file paths. For peekbox, tag v0.1.1 if code changed. For jhoard, do not create a repo, push, or tag; the outer bot does that.

## README usage (Stefan, Nov 28 2026, 6:15 AM)
Update README.md with a "How to use it" section in ASD-STE100 simple English. Include install (cargo and Docker), a complete minimal example config with every key explained, the commands and flags, how to run it as a service (Docker compose snippet), the metrics endpoint and the main series, how it fits with the other tool (jhoard writes to Garage, peekbox reads it over IMAP), and a short troubleshooting list. Every command and config in the README must be checked for real against the current binary (add a test or script that does this if practical). Get the README graded in the exhaustive review too.

Correction (Stefan, 6:17 AM): keep the README usage section TERSE, matching the existing README style and length. Short commands and one minimal config, not a manual. Drop anything that isn't needed to get it running. Put detail in docs/ only if it already exists there.
