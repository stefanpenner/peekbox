# pack handoff

Branch: pack
Base: c0aae6c
Tip: 7b1db7002984f5ef3e48cc780bf03f885e7963cc
This file is the next commit. Its parent is the tip.

The machine is this Mac. The CPU is Apple M4 Pro. The OS is macOS 27.0.
The bench does not use Garage. One in-memory mailbox holds 50 000 messages.

fetch p50: 3400.494 ms
fetch p99: 5343.339 ms
search p50: 3252.395 ms
search p99: 4603.459 ms

Bench command from the repo root:

`cargo test --release --config 'profile.release.strip="none"' --manifest-path crates/peekbox/Cargo.toml --bench mailbox -- --nocapture`

CI command in each crate directory:

`cargo fmt --check`
`cargo clippy --all-targets -- -D warnings -W clippy::pedantic`
`cargo test`

Crates: peekbox, peekbox-auth, peekbox-imap, peekbox-metrics, peekbox-store.
The workflow file is `.github/workflows/ci.yml`. It does not publish a release.
