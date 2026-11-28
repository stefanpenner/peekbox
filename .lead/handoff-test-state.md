# Test state handoff

Branch: test-state
Base: c07d9852eadeec97e9bee71a845fc93d4b3b3feb
Code commit: 114e17fbaff14e33efd3b8c472b84580a7d24de1
The tip commit only adds this file.

The five helpers had the same body.
The body is `JmapState::new(email, "m1", "c1", "a1").unwrap()`.
The owner is `crates/peekbox-store/src/test_state.rs`.
`catalog.rs`, `commit.rs`, `memory.rs`, `resume.rs`, and `view.rs` call that function.
`lib.rs` only adds the `cfg(test)` module.
No production function changed.

Baseline command: `rustcheck . --clippy`
Baseline result: `PASS  fmt ok · clippy ok · test ok (.)`

Proof command: `rustcheck . --clippy`
Proof result: `PASS  fmt ok · clippy ok · test ok (.)`

Pedantic command: `cargo clippy --offline --all-targets -- -D warnings -W clippy::pedantic`
Pedantic result: clean

Rustc: 1.98.1

Code taste: one stub owner in the store crate. The grade is gold. The paid path did not change.

```
crates/peekbox-store/src/test_state.rs
L0 state core
```
