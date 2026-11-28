# IMAP fuzz handoff

Fuzz commit: 59f213a575901ab23d165d9ba40e0f49047874b7
Drop commit: fe7f69c5dc4d982723d295ac854b683800103bc6
Format commit: cd4c7ff796d743adc0c21aa46f8ac24932b1cfed
Base: e5084a500af2ea438a4dd6d28a296c94e30fbad8
The branch tip is the child of that base. That child adds the MIME, manifest, and SASL targets.
Branch: fuzz

The harness is in `fuzz/`. It calls public functions only. This commit does not edit a library crate.

## command

- Calls: `Session::push`, `seqset::parse_set`, `seqset::resolve_sequence`, `seqset::resolve_uids`, `reject::is_write`
- Clock: 2026-11-28T01:02:39Z to 2026-11-28T01:32:48Z
- Wall time: 1809 seconds
- Last libFuzzer counter: 2423480
- Crash count: 1
- Artifact: `fuzz/artifacts/command/oom-1bc8da3b77331df5c1e217c6d62ab798e40c13bb`
- libFuzzer reports out-of-memory. It used 2144Mb. The limit is 2048Mb.
- `Session::push` grows one output buffer to 1107296256 bytes.
- The input contains the literal `{05+}`.
- `take_literal` searches for `{5+}`. The search misses. The function restores the same buffer and returns BAD. `push` repeats until the process is out of memory.
- This is not a Rust panic. Do not hide it.
- Re-run after the literal fix, on the base commit.
- Clock: 2026-11-28T02:31:40Z to 2026-11-28T03:02:00Z
- Runtime: 1801 seconds
- Last libFuzzer counter: 2392073
- Crash count: 0
- The old artifact stays.

## section

- Call: `section::slice_partial`
- Clock: 2026-11-28T01:02:39Z to 2026-11-28T01:32:41Z
- Runtime: 1801 seconds
- Runs: 14953906
- Crash count: 0

## literal

- Call: `Session::push`
- The harness sends `{length}` and `{length+}`. It also pushes the raw bytes.
- Clock: 2026-11-28T01:02:39Z to 2026-11-28T01:32:41Z
- Runtime: 1801 seconds
- Runs: 2857901
- Crash count: 0

Smoke runs were 10 seconds each. The crash count was 0.

Command: `cargo +nightly fuzz run --fuzz-dir fuzz <target> -- -max_total_time=1800`
Nightly rustc: 1.99.0-nightly (3659db0d3 2026-07-05)
The fuzz package pins the Apple linker. The machine `cc` is Zig.

## mime

- Calls: public store commit, then `Session::push` of `FETCH 1 (BODYSTRUCTURE)`
- `structure` stays private. The message bytes are the fuzz input.
- Clock: 2026-11-28T03:11:45Z to 2026-11-28T03:41:48Z
- Runtime: 1801 seconds
- Last libFuzzer counter: 2634922
- Crash count: 0

## manifest

- Call: `Manifest::parse`, then `canonical`
- Clock: 2026-11-28T03:41:48Z to 2026-11-28T04:11:51Z
- Runtime: 1801 seconds
- Last libFuzzer counter: 15454534
- Crash count: 0

## auth

- Calls: `login_username`, `Directory::login_password`, `Directory::plain`, `Directory::oauthbearer`, `Directory::xoauth2`
- Clock: 2026-11-28T04:11:51Z to 2026-11-28T04:41:53Z
- Runtime: 1801 seconds
- Last libFuzzer counter: 44935793
- Crash count: 0

Smoke runs for these three targets were 10 seconds each. The crash count was 0.
