# S3 handoff

Endpoint: http://127.0.0.1:3920
Image: dxflrs/garage:v1.0.1
Container name: peekbox-s3live-garage
Bucket: peekbox
Region: garage
Host port: 3920
The container is removed.

Command: cargo test --manifest-path crates/peekbox-store/Cargo.toml --offline s3_round_trip_when_endpoint_is_set -- --nocapture

```
running 1 test
test s3::tests::s3_round_trip_when_endpoint_is_set ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 45 filtered out; finished in 0.27s
```

Crash checks:

- A torn manifest is already covered by `invalid_and_incomplete_manifests_are_skipped`.
- A missing blob was not covered. The new test is `a_missing_blob_is_not_emitted`. The read does not emit that message.
- A pointer swap during a read was not covered. The new test is `a_pointer_swap_during_a_read_stays_a_hint`. The pointer is a hint. The read still emits both messages.

`rustcheck` on `crates/peekbox-store` passed after those tests.
