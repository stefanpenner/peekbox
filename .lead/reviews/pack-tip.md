tip: a2bb8908e3d6d7f39a699eba722f813382ce44af
verdict: NO-GO
model: The server is read-only. Garage is the store. The image is one static musl binary with no shell and no secret. CI runs fmt, pedantic clippy, and tests for each crate and does not publish. The bench commits 50 000 messages, then times one FETCH and one flag SEARCH. The clock in `measure` does not include `load_mailbox`.
direction: closer. The pack adds the license, CI, the bench, and an image. The image build inputs are not pinned.

| sev | cause | finding | evidence |
| --- | --- | --- | --- |
| P1 | breaks model | The build base is a tag and has no checksum. `musl-dev` has no version. Pin the base by digest and pin `musl-dev`. | `Dockerfile:4`, `Dockerfile:6` |
| P1 | breaks model | A copy of `crates/peekbox` includes a host `target` directory when that directory exists. Exclude `target` from the image build. | `Dockerfile:13` |
| P2 | misread | The final image has no CA bundle. The S3 client uses native roots, so an https Garage endpoint fails. Add a CA bundle. | `Dockerfile:19`, `crates/peekbox/Cargo.lock:1524` |

errors: none. These files do not change a server error path. A bad bench fixture panics in the test.

tla: skip. This change has no shared mutable state machine.
