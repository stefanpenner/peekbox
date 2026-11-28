# Bench

The machine is this Mac. The CPU is Apple M4 Pro. The OS is macOS 27.0.

The bench does not use Garage. It loads 50 000 messages in one in-memory mailbox.

The bench fetches one message with `FETCH 1 (BODY.PEEK[])`. The bench searches one flag with `UID SEARCH SEEN`.

Warmup count is 5. Sample count is 100. The build is release. The percentile is nearest rank.

On this Mac, set `profile.release.strip` to `none`. Without that setting, the release build did not load proc-macro crates.

`cargo bench` ignores this test. Repeat with this command from the repo root:

`cargo test --release --config 'profile.release.strip="none"' --manifest-path crates/peekbox/Cargo.toml --bench mailbox -- --nocapture`

| op | p50 ms | p99 ms |
| --- | --- | --- |
| fetch one message | 3400.494 | 5343.339 |
| search one flag | 3252.395 | 4603.459 |
