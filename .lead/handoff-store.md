# peekbox-store handoff

Crate commit: 6329d0dd47b896ac8e149323bc3df5a6e91546aa
Branch: store
The branch tip is the child of that commit. The child only adds this file.

Test command: cargo test --manifest-path crates/peekbox-store/Cargo.toml --offline --all-targets
Pass count: 35

Clippy command: cargo clippy --manifest-path crates/peekbox-store/Cargo.toml --offline --all-targets -- -D warnings -W clippy::pedantic
Clippy result: clean
fmt command: cargo fmt --all -- --check
fmt result: clean

Code-taste: gold for view, commit, prune, resume, merge, uid, seqmap, key, manifest, policy, error, read, store, bucket, s3, and lib. catalog is ok. memory is ok. No fail mark.

S3 gap: Docker Desktop did start. No Garage image is local. PEEKBOX_S3_ENDPOINT is unset. The S3 test returns before a network call.

Resume reads the newest confirm or snapshot. A crash before the confirm PUT does not advance state. A second confirm with the same parent is a fork. No code writes state/{account}/pull.json.

visible_view counts a fork on confirmed manifests. A confirm stamp and the next delta share a parent. That pair is not a fork.

A later root may use parent 0 and seq above 1. That covers an orphan at seq 1.
