# manifest-prefix handoff

Branch: manifest-prefix
Base: 0e136eea99d60527972bd37778a3c572fa0ad331
Code tip: fa63139e34224c61969936495dfd7bec68875b62
This note is the next commit. It does not change the code.

Behavior is the same.
The listed manifest keys stay the same.
prefix_of calls manifest_prefix with an empty bucket prefix.
It appends one slash.
That slash keeps the directory boundary.
manifest_prefix does not include that slash.
prefix_of does not build manifests/{id}/{id}/ again.
key.rs is unchanged.

The admin prune read stays.
An empty bucket prefix stays empty.
A smaller prune total still adds nothing.

Do not land this branch.
Do not push this branch.

## Proof

Toolchain: rustc 1.98.1.
RUSTC is /Users/stef/.rustup/toolchains/1.98-aarch64-apple-darwin/bin/rustc.
CARGO_TARGET_DIR=/Users/stef/.cache/cargo-target.
The directory is crates/peekbox.

Before the edit, `rustcheck . --clippy` passed.
The line was `PASS  fmt ok · clippy ok · test ok (.)`.
After the edit, `rustcheck . --clippy` passed.
The line was `PASS  fmt ok · clippy ok · test ok (.)`.
`cargo clippy --manifest-path Cargo.toml --all-targets -- -D warnings -D clippy::pedantic` passed.
That command ran in crates/peekbox.
