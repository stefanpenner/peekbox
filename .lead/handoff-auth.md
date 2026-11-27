# peekbox-auth handoff

Code commit: 873f1cc54ef9f8f952fc64467a7bd9cc8fb76cab
Fix commit: 5a54ac72f2b9ac7938816e289a1e55e4afecf321
Kept tip: b9f80f3129a5d0a25e883b0ebf6e91a62a854fcc
Branch: auth
Base: dbdfd78
The code commit is rebased onto master. The branch tip is the child of the fix commit. That child only updates this file.

Working directory: crates/peekbox-auth
Set CARGO_TARGET_DIR to the repo target directory. The root gitignore ignores /target.

Test command: cargo test --manifest-path crates/peekbox-auth/Cargo.toml --offline --all-targets
Pass count: 27
The same command passed on two runs. The fake server reads the POST body before the reply.

Clippy command: cargo clippy --offline --all-targets -- -D warnings -W clippy::pedantic
Clippy result: clean
fmt command: cargo fmt --all -- --check
fmt result: clean

Code-taste: gold for lib, error, config, password, plain, login, bearer, and secret. introspect is gold on isolate and read. introspect perf is ok. Each check builds a new ureq agent. No fail mark.

The crate does not speak IMAP bytes. Introspection opens one HTTP call. OAUTHBEARER and XOAUTH2 use one ureq client. Tests use a local fake response. A bad user and a bad password share one denial. The client secret is a file path. Error text omits the password and the token.

TLA+ is outside this crate. The check is a function plus a two-step SASL LOGIN. Hostile samples cover the parsers. This handoff has no cargo-fuzz run.
