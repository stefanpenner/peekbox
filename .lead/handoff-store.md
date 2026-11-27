# peekbox-store handoff

Repair commit: 9ab7eaf1d13799f67d67c316c6b24ee02fe5a5b8
Branch: store
Base: fe40d57
The branch tip is the child of the repair commit. That child only adds this file.

Test command: cargo test --manifest-path crates/peekbox-store/Cargo.toml --offline --all-targets
Pass count: 42

Clippy command: cargo clippy --manifest-path crates/peekbox-store/Cargo.toml --offline --all-targets -- -D warnings -W clippy::pedantic
Clippy result: clean
fmt command: cargo fmt --all -- --check
fmt result: clean

Code-taste: gold for view, commit, prune, resume, merge, uid, seqmap, key, manifest, policy, error, read, store, bucket, s3, and lib. catalog is ok. memory is ok. No fail mark.

S3 gap: Docker Desktop did start. No Garage image is local. PEEKBOX_S3_ENDPOINT is unset. The S3 test returns before a network call.

Resume compares a parent inside one tree. The newest written tree wins across trees.

visible_view emits the union of every complete manifest. A snapshot that omits an older jmap_id records a fork and still emits that id. The wire uid is synth_uid of that jmap_id only.

select_prune keeps a key only when every jmap_id is on the retained snapshot. A null jmap_state is invalid. A parent seq at or above the manifest seq is invalid. A bad admin body is a parse error.

The contact tip follows the lowest key. A confirm stamp and the next data manifest stay one chain. A later root may use parent 0 with seq above 1. The crate does not write state/{account}/pull.json.

A list delta and a contact delta reject a null jmap_state. An absent field stays empty.
