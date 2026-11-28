tip: 865668baa9ef7320c53a2e0be7a9fed32dd2272f
verdict: GO
model: seqmap owns uid_of and seq_of. Sequence numbers start at 1. A missing value is none.
merge owns the manifest. The same id keeps its uid, blob, and size, and takes the new flags and date.
A new id takes uidnext. uidvalidity stays. A bad flag is an error.
select_prune owns prune selection. The seq must be below the retained seq. The age must be greater than retention_secs.
Every id on the record must be in the retained snapshot.
sync_state owns the resume result. A delta is not a candidate. Two candidates with the same parent are a fork. Otherwise the highest seq wins. An empty candidate set is none.
direction: closer. The four tests read the spec vectors and check each case. The bodies of sync_state, select_prune, merge, uid_of, and seq_of are unchanged. The fork confirm now has the four tokens a candidate needs. The result stays fork.

| sev | cause | finding | evidence |
| --- | --- | --- | --- |

errors: none. The change adds no production failure point. merge_json checks the existing bad-flag error.

tla: skip. The brief says skip. The change adds tests only. It does not change a state machine.
