tip: dbdfd78de4e995e7572155859b0861c025e7f7ce
verdict: GO
tests: 1 passed, 0 failed
model: The server owns sockets, auth, commands, errors, Garage calls, the cache, and mailbox manifests. This crate owns the registry. It records one sample and renders Prometheus text. It does not open a socket. Each name in docs/IMAP.md renders once. A counter has one `_total` suffix. A seconds unit has one `_seconds` suffix. Histogram `_bucket`, `_sum`, and `_count` lines are that histogram. The alerts in docs/STORAGE.md use the same manifest names.
direction: closer. The sampled text has each documented name once. No name is missing, extra, or doubled.

errors: none. `render` writes a `String`. That writer does not fail.

tla: skip. This crate records independent samples and renders text. It has no protocol and no derived shared state.
