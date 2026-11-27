# peekbox-metrics handoff

Branch: metrics
Base: 3dfcaeb
Series tip: 4b6f73c4911f446a018576861e19f4daedd762c4
This file is the branch tip commit. Its parent is the series tip.

Test command: cargo test --manifest-path crates/peekbox-metrics/Cargo.toml --offline --all-targets
Pass count: 1

Clippy command: cargo clippy --manifest-path crates/peekbox-metrics/Cargo.toml --offline --all-targets -- -D warnings -W clippy::pedantic
Clippy result: clean

fmt command: cargo fmt --all -- --check
fmt result: clean

rustcheck result: PASS fmt ok · test ok

Code-taste grade: gold
File: crates/peekbox-metrics/src/lib.rs
Isolate: gold
Perf: gold
Read: gold
Note: each labeled sample builds one owned label set
Fail marks: none

Spine: record one sample, then render Prometheus text.

```
crates/peekbox-metrics/src/lib.rs
L0 record_auth
L1   get_or_create
L2     inc core
L0 render
L1   encode core
```

The crate does not open a socket.
The Prometheus text encoder adds `_total` to each counter.
Histogram bounds are the Go client latency bounds.
The contract does not name those bounds.
The pin is prometheus-client 0.26.0.
Cargo.lock stores the checksums.
