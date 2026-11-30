# cache metric handoff

Branch: cache-metric-e2e
Base: e3d9b195e386ce38ac43e43e9fd096487a2eeee3
Tip: d17d4802dabc9297a38d987c332f457c52b7e200
This note is the next commit. It does not change the code.

A warm read records no Garage sample.
The cache is outside the meter.
A hit does not call Metered.
A real store call still records one sample.
serve builds that stack with settings.idle_poll.
main passes the raw S3 store.

The first read of one message records HEAD 1.
The second read keeps HEAD, GET, and LIST at those counts.

Before the move, the second read recorded HEAD 2.
The mailbox had one blob.
The extra sample was one HEAD for that blob.

SharedStore forwards note_fork to the inner reader.
The live store is SharedStore around Metered.
read_mailbox calls note_fork on that store.
The test builds that store with metered_store.

Test:

- store::tests::one_fork_read_adds_one_to_the_fork_total
- store::tests::a_second_read_does_not_grow_the_head_metric

The first fork read adds 1 to peekbox_manifest_fork_total.
The second read adds 1 more. The total is 2.
Before the forward, that series stayed absent.

The inner-store count test stays.
That test is store::tests::a_shared_store_keeps_the_cache_across_reads.

The cache does not store a blob body.
A read of one body may still record one GET.

A cached list row has no written_unix.
Metered sets the age gauge from the real list.
A hit does not move that gauge.

Taste grade: gold.

Spine: serve shares one cached store, then accepts sockets.

| file | isolate | perf | read | note |
| --- | --- | --- | --- | --- |
| crates/peekbox/src/serve.rs | gold | gold | gold | metered_store is the stack step |
| crates/peekbox/src/main.rs | gold | gold | gold | passes the raw store |
| crates/peekbox/src/store.rs | gold | gold | gold | one function holds the order |

```
crates/peekbox/src/serve.rs
L0 serve
L1   install_crypto
L1   metered_store core
L1   TcpListener::bind
L1   accept_tls
L1   accept_plain

crates/peekbox/src/store.rs
L0 metered_store core
```

No new leak.
