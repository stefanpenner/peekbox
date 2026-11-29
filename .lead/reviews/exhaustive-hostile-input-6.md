GO d6f5f44a3db34b6d8dc29b165bb346f67e897ea5

No panic, hang, or out-of-bounds read in the hostile parsers.

Findings: none.

Checked, not findings:
- `literal_reject` is the one length rule. `literal_skip` returns the body length. A partial header stays in the buffer. `session/bytes.rs` lines 236-272 and 407-530.
- A NUL in message bytes returns `FetchFail::Nul`, then `NO store`. It does not panic. `fetch.rs` lines 150-156 and 288-291.
- A missing part stays NIL. `fetch.rs` lines 132-134. `body.rs` lines 80-81.
- `path_id("a/b")` is `x612f62`. That shared key is not a finding. `key.rs` lines 10-16.
- Date `9999-99-99` matches the pattern and does not panic. `manifest.rs` lines 317-337. `body.rs` lines 26-29.
- A quoted comma is one address. It does not panic. `body.rs` lines 278-308.

Checks:
- `rustcheck --clippy .` in `crates/peekbox-imap`: PASS (fmt, clippy, test). rustc 1.98.1.
- `rustcheck --clippy .` in `crates/peekbox-store`: PASS (fmt, clippy, test). rustc 1.98.1.
- Existing fuzz targets were not run again. The task says they already ran.

Review path: `/Users/stef/src/peekbox/.lead/reviews/exhaustive-hostile-input-6.md`
Verdict: GO
