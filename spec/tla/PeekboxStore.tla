------------------------------ MODULE PeekboxStore ------------------------------
(***************************************************************************)
(* One mailbox, two writers, at most two messages.                         *)
(* Manifest keys are immutable. The pointer is a last-writer-wins hint.    *)
(* A confirm PUT commits entries and the JMAP token together.              *)
(* There is no pull.json. Compact writes one snapshot. Prune deletes only  *)
(* a manifest older than the newest snapshot and older than retention.     *)
(* Reorder false: a newly visible key sorts after every visible key.       *)
(* Reorder true: a lower key may become visible later.                     *)
(* A stored uid is 1, 2, or 3. The served uid is that stored uid.          *)
(***************************************************************************)

EXTENDS Integers, FiniteSets

CONSTANTS Reorder, Retention, MaxPin

ASSUME Retention > MaxPin

MaxSeq == 6
MaxNow == 3
MaxUid == 3
Writers == {"w1", "w2"}
Msgs == {1, 2}
PullFile == "none"

VARIABLES wr, st, cm, ptr, now, rd, gh

vars == <<wr, st, cm, ptr, now, rd, gh>>

(***************************************************************************)
(* Records.                                                                *)
(***************************************************************************)

Tie(w) == IF w = "w1" THEN 1 ELSE 2

WData(w) ==
  [ seq |-> wr.high[w] + 1,
    tie |-> Tie(w),
    parent |-> wr.parent[w],
    e1 |-> wr.e1[w],
    e2 |-> wr.e2[w],
    unxt |-> wr.unxt[w],
    kind |-> wr.kindD[w],
    tok |-> IF wr.kindD[w] = "snapshot" THEN wr.tok[w] ELSE 0,
    uidv |-> 1,
    who |-> w,
    part |-> "data" ]

WConf(w) ==
  [ seq |-> wr.high[w] + 2,
    tie |-> Tie(w),
    parent |-> wr.high[w] + 1,
    e1 |-> wr.e1[w],
    e2 |-> wr.e2[w],
    unxt |-> wr.unxt[w],
    kind |-> "confirm",
    tok |-> wr.tok[w],
    uidv |-> 1,
    who |-> w,
    part |-> "conf" ]

CData ==
  [ seq |-> cm.seq,
    tie |-> 3,
    parent |-> cm.parent,
    e1 |-> cm.e1,
    e2 |-> cm.e2,
    unxt |-> cm.unxt,
    kind |-> "snapshot",
    tok |-> cm.tok,
    uidv |-> 1,
    who |-> "c",
    part |-> "data" ]

CConf ==
  [ seq |-> cm.seq + 1,
    tie |-> 3,
    parent |-> cm.seq,
    e1 |-> cm.e1,
    e2 |-> cm.e2,
    unxt |-> cm.unxt,
    kind |-> "confirm",
    tok |-> cm.tok,
    uidv |-> 1,
    who |-> "c",
    part |-> "conf" ]

VisibleMans ==
  (IF st.dataV["w1"] THEN {WData("w1")} ELSE {})
  \cup (IF st.dataV["w2"] THEN {WData("w2")} ELSE {})
  \cup (IF st.confV["w1"] THEN {WConf("w1")} ELSE {})
  \cup (IF st.confV["w2"] THEN {WConf("w2")} ELSE {})
  \cup (IF cm.v THEN {CData} ELSE {})
  \cup (IF cm.confV THEN {CConf} ELSE {})

StoredMans ==
  (IF st.dataS["w1"] THEN {WData("w1")} ELSE {})
  \cup (IF st.dataS["w2"] THEN {WData("w2")} ELSE {})
  \cup (IF st.confS["w1"] THEN {WConf("w1")} ELSE {})
  \cup (IF st.confS["w2"] THEN {WConf("w2")} ELSE {})
  \cup (IF cm.s THEN {CData} ELSE {})
  \cup (IF cm.confS THEN {CConf} ELSE {})

BlobsVis(m) ==
  /\ (m.e1 = 0 \/ st.blobV[1])
  /\ (m.e2 = 0 \/ st.blobV[2])

BlobsHeld(m) ==
  /\ (m.e1 = 0 \/ st.blobS[1])
  /\ (m.e2 = 0 \/ st.blobS[2])

VisibleComplete == { m \in VisibleMans : BlobsVis(m) }

IsConfirmed(m) ==
  \E n \in VisibleComplete : n.parent = m.seq

Snaps ==
  { m \in VisibleComplete :
      m.kind = "snapshot" /\ IsConfirmed(m) }

HasSnap == Snaps # {}

Newest ==
  CHOOSE m \in Snaps :
    \A n \in Snaps :
      \/ n = m
      \/ n.seq < m.seq
      \/ (n.seq = m.seq /\ ~ (n.tie < m.tie))

NewestSeq == IF HasSnap THEN Newest.seq ELSE 0

KeyLt(a, b) ==
  \/ a.seq < b.seq
  \/ (a.seq = b.seq /\ a.tie < b.tie)

MinMan(S) ==
  CHOOSE m \in S : \A n \in S : n = m \/ ~ KeyLt(n, m)

StartSeq == IF HasSnap THEN Newest.seq ELSE 0

Loaded ==
  { m \in VisibleComplete :
      \/ ~ HasSnap
      \/ m.seq >= StartSeq }

ConfirmedLoaded == { m \in Loaded : IsConfirmed(m) }

Extends(m, a1, a2) ==
  /\ (a1 = 0 \/ m.e1 = a1)
  /\ (a2 = 0 \/ m.e2 = a2)

Kids(cur, a1, a2) ==
  { m \in ConfirmedLoaded :
      /\ m.parent = cur
      /\ m.seq > cur
      /\ Extends(m, a1, a2) }

RECURSIVE Walk(_)
Walk(stack) ==
  LET cur == stack.seq
      a1 == stack.e1
      a2 == stack.e2
      ks == Kids(cur, a1, a2)
  IN IF \/ stack.n >= 4
        \/ ks = {}
     THEN stack
     ELSE LET m == MinMan(ks)
          IN Walk([ seq |-> m.seq,
                    e1 |-> m.e1,
                    e2 |-> m.e2,
                    n |-> stack.n + 1,
                    multi |-> stack.multi \/ Cardinality(ks) > 1,
                    seen |-> stack.seen \cup {m} ])

WalkFrom ==
  IF HasSnap
  THEN Walk([ seq |-> Newest.seq,
              e1 |-> Newest.e1,
              e2 |-> Newest.e2,
              n |-> 0,
              multi |-> FALSE,
              seen |-> {Newest} ])
  ELSE Walk([ seq |-> 0, e1 |-> 0, e2 |-> 0,
              n |-> 0, multi |-> FALSE, seen |-> {} ])

\* Ids come from the newest confirmed snapshot and from manifests that descend from it.
\* No confirmed snapshot: every complete manifest supplies its ids.
M0 == IF HasSnap THEN {Newest} ELSE VisibleComplete
M1 == M0 \cup { m \in VisibleComplete : \E p \in M0 : m.parent = p.seq /\ m # p }
M2 == M1 \cup { m \in VisibleComplete : \E p \in M1 : m.parent = p.seq /\ m # p }
M3 == M2 \cup { m \in VisibleComplete : \E p \in M2 : m.parent = p.seq /\ m # p }
M4 == M3 \cup { m \in VisibleComplete : \E p \in M3 : m.parent = p.seq /\ m # p }
M5 == M4 \cup { m \in VisibleComplete : \E p \in M4 : m.parent = p.seq /\ m # p }
M6 == M5 \cup { m \in VisibleComplete : \E p \in M5 : m.parent = p.seq /\ m # p }
Members == M6

\* A newer snapshot omits an id. That id leaves the folder. Blobs stay.
Src1 == { m \in Members : m.e1 # 0 }
Src2 == { m \in Members : m.e2 # 0 }

\* The oldest complete manifest that holds a live message claims its stored uid.
Held1 == { m \in VisibleComplete : m.e1 # 0 }
Held2 == { m \in VisibleComplete : m.e2 # 0 }
Store1 == IF Src1 = {} THEN 0 ELSE MinMan(Held1).e1
Store2 == IF Src2 = {} THEN 0 ELSE MinMan(Held2).e2

\* The served uid is that stored uid. It is not a hash.
Wire ==
  [ w1 |-> Store1,
    w2 |-> Store2 ]

\* Highest seq, then the lowest tie. That manifest supplies uidnext.
UidMan ==
  CHOOSE m \in VisibleComplete :
    \A n \in VisibleComplete :
      \/ n = m
      \/ n.seq < m.seq
      \/ (n.seq = m.seq /\ m.tie < n.tie)
TipUnxt == IF VisibleComplete = {} THEN 1 ELSE UidMan.unxt
TipUidv == IF VisibleComplete = {} THEN 1 ELSE UidMan.uidv

\* A confirmed manifest has a complete child. A confirm stamp has none.
\* The stamp may share its parent with the next data manifest.
Confirmed == { m \in VisibleComplete : IsConfirmed(m) }

\* Two confirmed manifests that share a parent are a fork.
\* The unconfirmed confirm stamp is not in this set.
ShareParent ==
  \E a, b \in Confirmed : a # b /\ a.parent = b.parent

\* Two complete confirms that share a parent are a fork.
ShareConfirm ==
  \E a, b \in VisibleComplete :
    /\ a # b
    /\ a.kind = "confirm"
    /\ b.kind = "confirm"
    /\ a.parent = b.parent

\* An omitted id leaves the folder. That removal is not a fork.
SnapOmits == FALSE

\* Ancestors of the newest snapshot. A confirmed ancestor is not a fork.
Hits(seq) == { m \in Confirmed : m.seq = seq }

A1 == IF HasSnap THEN Hits(Newest.parent) ELSE {}
A2 == UNION { Hits(a.parent) : a \in A1 }
A3 == UNION { Hits(a.parent) : a \in A2 }
A4 == UNION { Hits(a.parent) : a \in A3 }
A5 == UNION { Hits(a.parent) : a \in A4 }
A6 == UNION { Hits(a.parent) : a \in A5 }
Ancestors == A1 \cup A2 \cup A3 \cup A4 \cup A5 \cup A6

\* A confirmed manifest outside the walk and outside the ancestors is a fork.
OffChain ==
  \E m \in Confirmed : m \notin WalkFrom.seen /\ m \notin Ancestors

ForkNow ==
  \/ ShareParent
  \/ ShareConfirm
  \/ OffChain
  \/ WalkFrom.multi
  \/ SnapOmits

View ==
  [ w1 |-> Wire.w1,
    w2 |-> Wire.w2,
    s1 |-> Store1,
    s2 |-> Store2,
    empty |-> Wire.w1 = 0 /\ Wire.w2 = 0,
    tip |-> WalkFrom.seq,
    multi |-> WalkFrom.multi,
    fork |-> ForkNow,
    hasSnap |-> HasSnap,
    unxt |-> TipUnxt,
    uidv |-> TipUidv,
    bad |-> (Store1 # 0 /\ Store1 >= TipUnxt)
            \/ (Store2 # 0 /\ Store2 >= TipUnxt) ]

(***************************************************************************)
(* Resume. A candidate is a complete confirm whose parent data is          *)
(* complete, or a complete snapshot that has a child.                      *)
(* One confirm and one later snapshot that has a child may share a parent. *)
(* That pair is one chain. Resume returns the highest token.               *)
(* A snapshot or a delta with no child is not a fork.                      *)
(* A delta that has a child on that parent is a fork.                      *)
(* A second snapshot that has a child is a fork.                           *)
(* A second confirm is a fork. Resume does not return a token for a fork.  *)
(***************************************************************************)

ParentData(m) ==
  \E p \in VisibleComplete : p.part = "data" /\ p.seq = m.parent

Cand ==
  { m \in VisibleComplete :
      \/ (m.kind = "confirm" /\ ParentData(m))
      \/ (m.kind = "snapshot" /\ IsConfirmed(m)) }

ConfirmsAt(p) ==
  { m \in VisibleComplete : m.kind = "confirm" /\ m.parent = p }

SnapsWithChild(p) ==
  { m \in VisibleComplete :
      m.kind = "snapshot" /\ m.parent = p /\ IsConfirmed(m) }

DeltasWithChild(p) ==
  { m \in VisibleComplete :
      m.kind = "delta" /\ m.parent = p /\ IsConfirmed(m) }

\* One confirm and one later snapshot. A childless row does not count.
OneChain(p) ==
  /\ Cardinality(ConfirmsAt(p)) = 1
  /\ Cardinality(SnapsWithChild(p)) = 1
  /\ DeltasWithChild(p) = {}
  /\ (CHOOSE m \in SnapsWithChild(p) : TRUE).seq
       > (CHOOSE m \in ConfirmsAt(p) : TRUE).seq

CandShare ==
  \E a, b \in Cand :
    /\ a # b
    /\ a.parent = b.parent
    /\ ~ OneChain(a.parent)

ResumePick ==
  CHOOSE m \in Cand :
    \A n \in Cand :
      \/ n = m
      \/ n.seq < m.seq
      \/ (n.seq = m.seq /\ ~ (n.tie < m.tie))

Resume ==
  IF Cand = {}
  THEN [ kind |-> "none", tok |-> 0, seq |-> 0, parent |-> 0 ]
  ELSE IF CandShare
  THEN [ kind |-> "fork", tok |-> 0, seq |-> 0, parent |-> 0 ]
  ELSE [ kind |-> "token",
         tok |-> ResumePick.tok,
         seq |-> ResumePick.seq,
         parent |-> ResumePick.parent ]

HighestVis ==
  IF VisibleMans = {}
  THEN 0
  ELSE LET m == CHOOSE x \in VisibleMans :
                  \A y \in VisibleMans : y.seq <= x.seq
       IN m.seq

CompleteKeys == { <<m.seq, m.tie>> : m \in VisibleComplete }

\* Prefix: a key may enter the complete set only if it sorts after every
\* complete key. Blob lag remains for any reveal that does not do that.
\* Reorder: a lower key may become complete later.
CanEnter(seq, tie) ==
  \/ Reorder
  \/ \A k \in CompleteKeys : k[1] < seq \/ (k[1] = seq /\ k[2] < tie)

BlobsVisIf(m, i) ==
  /\ (m.e1 = 0 \/ i = 1 \/ st.blobV[1])
  /\ (m.e2 = 0 \/ i = 2 \/ st.blobV[2])

NewlyComplete(m, i) ==
  /\ m \in VisibleMans
  /\ ~ BlobsVis(m)
  /\ BlobsVisIf(m, i)

(***************************************************************************)
(* Actions.                                                                *)
(***************************************************************************)

Own(w) == IF w = "w1" THEN 1 ELSE 2

Begin(w) ==
  /\ wr.phase[w] = "idle"
  /\ LET v == View
         hi == HighestVis
         ownOn == IF Own(w) = 1 THEN v.w1 # 0 ELSE v.w2 # 0
         b1 == IF v.empty THEN 0 ELSE v.s1
         b2 == IF v.empty THEN 0 ELSE v.s2
         neu == IF Own(w) = 1
                THEN IF b2 = 0 THEN 1 ELSE b2 + 1
                ELSE IF b1 = 0 THEN 1 ELSE b1 + 1
         e1n == IF Own(w) = 1 THEN neu ELSE b1
         e2n == IF Own(w) = 2 THEN neu ELSE b2
     IN /\ ~ ownOn
        /\ hi + 2 <= MaxSeq
        /\ neu <= MaxUid
        /\ wr' = [wr EXCEPT
             !.phase[w] = "open",
             !.parent[w] = IF v.empty \/ v.tip = 0 THEN 0 ELSE v.tip,
             !.high[w] = hi,
             !.e1[w] = e1n,
             !.e2[w] = e2n,
             !.unxt[w] = neu + 1,
             !.kindD[w] = IF v.hasSnap THEN "delta" ELSE "snapshot",
             !.b1[w] = b1,
             !.b2[w] = b2,
             !.tok[w] = hi + 2]
        /\ st' = [st EXCEPT
             !.blobS[Own(w)] = TRUE,
             !.blobEver[Own(w)] = TRUE,
             !.dataS[w] = TRUE,
             !.writtenD[w] = now]
        /\ UNCHANGED <<cm, ptr, now, rd, gh>>

\* Confirm stores the token. Ack sets the pointer. Lose leaves the pointer.
\* Die drops the open data before the confirm. The token does not advance.
PutAck(w) ==
  /\ wr.phase[w] = "open"
  /\ ~ st.confS[w]
  /\ wr' = [wr EXCEPT !.phase[w] = "ack"]
  /\ st' = [st EXCEPT !.confS[w] = TRUE, !.writtenC[w] = now]
  /\ ptr' = w
  /\ UNCHANGED <<cm, now, rd, gh>>

PutLose(w) ==
  /\ wr.phase[w] = "open"
  /\ ~ st.confS[w]
  /\ wr' = [wr EXCEPT !.phase[w] = "dead"]
  /\ st' = [st EXCEPT !.confS[w] = TRUE, !.writtenC[w] = now]
  /\ UNCHANGED <<cm, ptr, now, rd, gh>>

Die(w) ==
  /\ wr.phase[w] = "open"
  /\ wr' = [wr EXCEPT !.phase[w] = "dead"]
  /\ UNCHANGED <<st, cm, ptr, now, rd, gh>>

RevealData(w) ==
  /\ st.dataS[w]
  /\ ~ st.dataV[w]
  /\ ~ gh.prunedD[w]
  /\ BlobsVis(WData(w)) => CanEnter(wr.high[w] + 1, Tie(w))
  /\ st' = [st EXCEPT !.dataV[w] = TRUE]
  /\ UNCHANGED <<wr, cm, ptr, now, rd, gh>>

RevealConf(w) ==
  /\ st.confS[w]
  /\ ~ st.confV[w]
  /\ ~ gh.prunedC[w]
  /\ BlobsVis(WConf(w)) => CanEnter(wr.high[w] + 2, Tie(w))
  /\ st' = [st EXCEPT !.confV[w] = TRUE]
  /\ UNCHANGED <<wr, cm, ptr, now, rd, gh>>

RevealBlob(i) ==
  /\ st.blobS[i]
  /\ ~ st.blobV[i]
  /\ \A m \in VisibleMans : NewlyComplete(m, i) => CanEnter(m.seq, m.tie)
  /\ st' = [st EXCEPT !.blobV[i] = TRUE]
  /\ UNCHANGED <<wr, cm, ptr, now, rd, gh>>

Compact ==
  /\ cm.phase = "off"
  /\ LET v == View
         hi == HighestVis
         ce1 == v.s1
         ce2 == IF v.s2 = 0 THEN 0
                ELSE IF v.s2 = ce1 THEN ce1 + 1 ELSE v.s2
         mx == IF ce1 > ce2 THEN ce1 ELSE ce2
     IN /\ ~ v.empty
        /\ v.tip # 0
        /\ hi + 2 <= MaxSeq
        /\ mx + 1 <= 4
        /\ ce1 <= MaxUid
        /\ ce2 <= MaxUid
        /\ cm' = [cm EXCEPT
             !.phase = "open",
             !.parent = v.tip,
             !.seq = hi + 1,
             !.e1 = ce1,
             !.e2 = ce2,
             !.unxt = mx + 1,
             !.tok = hi + 2,
             !.written = now,
             !.s = TRUE]
        /\ UNCHANGED <<wr, st, ptr, now, rd, gh>>

CompactConfirm ==
  /\ cm.phase = "open"
  /\ ~ cm.confS
  /\ cm' = [cm EXCEPT !.phase = "done", !.confS = TRUE, !.cwritten = now]
  /\ UNCHANGED <<wr, st, ptr, now, rd, gh>>

CompactDie ==
  /\ cm.phase = "open"
  /\ cm' = [cm EXCEPT !.phase = "dead"]
  /\ UNCHANGED <<wr, st, ptr, now, rd, gh>>

RevealC ==
  /\ cm.s
  /\ ~ cm.v
  /\ ~ gh.prunedCS
  /\ BlobsVis(CData) => CanEnter(cm.seq, 3)
  /\ cm' = [cm EXCEPT !.v = TRUE]
  /\ UNCHANGED <<wr, st, ptr, now, rd, gh>>

RevealCConf ==
  /\ cm.confS
  /\ ~ cm.confV
  /\ ~ gh.prunedCC
  /\ BlobsVis(CConf) => CanEnter(cm.seq + 1, 3)
  /\ cm' = [cm EXCEPT !.confV = TRUE]
  /\ UNCHANGED <<wr, st, ptr, now, rd, gh>>

\* Prune only when the seq is below the snapshot, the age is above
\* retention, and every message on the manifest is also on the snapshot.
MayPrune(seq, written, stored, vis, e1, e2) ==
  /\ HasSnap
  /\ stored
  /\ vis
  /\ seq < NewestSeq
  /\ now - written > Retention
  /\ (e1 = 0 \/ Newest.e1 # 0)
  /\ (e2 = 0 \/ Newest.e2 # 0)

EligD(w) ==
  MayPrune(wr.high[w] + 1, st.writtenD[w], st.dataS[w], st.dataV[w],
           wr.e1[w], wr.e2[w])
EligC(w) ==
  MayPrune(wr.high[w] + 2, st.writtenC[w], st.confS[w], st.confV[w],
           wr.e1[w], wr.e2[w])
EligCS == MayPrune(cm.seq, cm.written, cm.s, cm.v, cm.e1, cm.e2)
EligCC == MayPrune(cm.seq + 1, cm.cwritten, cm.confS, cm.confV, cm.e1, cm.e2)

\* One prune pass deletes every selected manifest. It does not delete a blob.
Prune ==
  /\ \/ \E w \in Writers : EligD(w) \/ EligC(w)
     \/ EligCS
     \/ EligCC
  /\ st' = [st EXCEPT
       !.dataS = [w \in Writers |-> IF EligD(w) THEN FALSE ELSE st.dataS[w]],
       !.dataV = [w \in Writers |-> IF EligD(w) THEN FALSE ELSE st.dataV[w]],
       !.confS = [w \in Writers |-> IF EligC(w) THEN FALSE ELSE st.confS[w]],
       !.confV = [w \in Writers |-> IF EligC(w) THEN FALSE ELSE st.confV[w]]]
  /\ cm' = [cm EXCEPT
       !.s = IF EligCS THEN FALSE ELSE cm.s,
       !.v = IF EligCS THEN FALSE ELSE cm.v,
       !.confS = IF EligCC THEN FALSE ELSE cm.confS,
       !.confV = IF EligCC THEN FALSE ELSE cm.confV]
  /\ gh' = [gh EXCEPT
       !.prunedD = [w \in Writers |-> gh.prunedD[w] \/ EligD(w)],
       !.prunedC = [w \in Writers |-> gh.prunedC[w] \/ EligC(w)],
       !.pNowD = [w \in Writers |-> IF EligD(w) THEN now ELSE gh.pNowD[w]],
       !.pNowC = [w \in Writers |-> IF EligC(w) THEN now ELSE gh.pNowC[w]],
       !.retAtD = [w \in Writers |-> IF EligD(w) THEN NewestSeq ELSE gh.retAtD[w]],
       !.retAtC = [w \in Writers |-> IF EligC(w) THEN NewestSeq ELSE gh.retAtC[w]],
       !.prunedCS = gh.prunedCS \/ EligCS,
       !.prunedCC = gh.prunedCC \/ EligCC,
       !.pNowCS = IF EligCS THEN now ELSE gh.pNowCS,
       !.pNowCC = IF EligCC THEN now ELSE gh.pNowCC,
       !.retAtCS = IF EligCS THEN NewestSeq ELSE gh.retAtCS,
       !.retAtCC = IF EligCC THEN NewestSeq ELSE gh.retAtCC,
       !.cov1D = [w \in Writers |-> IF EligD(w) THEN Newest.e1 # 0 ELSE gh.cov1D[w]],
       !.cov2D = [w \in Writers |-> IF EligD(w) THEN Newest.e2 # 0 ELSE gh.cov2D[w]],
       !.cov1C = [w \in Writers |-> IF EligC(w) THEN Newest.e1 # 0 ELSE gh.cov1C[w]],
       !.cov2C = [w \in Writers |-> IF EligC(w) THEN Newest.e2 # 0 ELSE gh.cov2C[w]],
       !.cov1CS = IF EligCS THEN Newest.e1 # 0 ELSE gh.cov1CS,
       !.cov2CS = IF EligCS THEN Newest.e2 # 0 ELSE gh.cov2CS,
       !.cov1CC = IF EligCC THEN Newest.e1 # 0 ELSE gh.cov1CC,
       !.cov2CC = IF EligCC THEN Newest.e2 # 0 ELSE gh.cov2CC]
  /\ UNCHANGED <<wr, ptr, now, rd>>

Tick ==
  /\ now = 0
  /\ now' = MaxNow
  /\ UNCHANGED <<wr, st, cm, ptr, rd, gh>>

Read ==
  /\ LET v == View
     IN /\ \/ ~ rd.saw
           \/ rd.s1 # v.w1
           \/ rd.s2 # v.w2
           \/ ~ rd.pinOn
        /\ rd' = [ saw |-> TRUE,
                   s1 |-> v.w1,
                   s2 |-> v.w2,
                   pinOn |-> TRUE,
                   pinT |-> IF rd.pinOn THEN rd.pinT ELSE now,
                   p1 |-> IF rd.pinOn THEN rd.p1 ELSE v.w1,
                   p2 |-> IF rd.pinOn THEN rd.p2 ELSE v.w2 ]
  /\ UNCHANGED <<wr, st, cm, ptr, now, gh>>

Idle == UNCHANGED vars

Next ==
  \/ \E w \in Writers : \/ Begin(w)
                        \/ PutAck(w)
                        \/ PutLose(w)
                        \/ Die(w)
                        \/ RevealData(w)
                        \/ RevealConf(w)
  \/ \E i \in Msgs : RevealBlob(i)
  \/ Compact
  \/ CompactConfirm
  \/ CompactDie
  \/ RevealC
  \/ RevealCConf
  \/ Prune
  \/ Tick
  \/ Read
  \/ Idle

(***************************************************************************)
(* Invariants.                                                             *)
(***************************************************************************)

UidOK(e1, e2, unxt, b1, b2) ==
  /\ (e1 = 0 \/ (1 <= e1 /\ e1 < unxt /\ e1 <= MaxUid))
  /\ (e2 = 0 \/ (1 <= e2 /\ e2 < unxt /\ e2 <= MaxUid))
  /\ (e1 = 0 \/ e2 = 0 \/ e1 # e2)
  /\ (e1 = 0 \/ e1 = b1 \/ (e1 > b1 /\ e1 > b2))
  /\ (e2 = 0 \/ e2 = b2 \/ (e2 > b1 /\ e2 > b2))
  /\ (b1 = 0 /\ b2 = 0) =>
       \/ (e1 = 1 /\ e2 = 0 /\ unxt = 2)
       \/ (e2 = 1 /\ e1 = 0 /\ unxt = 2)
       \/ (e1 = 0 /\ e2 = 0)

TypeOK ==
  /\ wr.phase \in [Writers -> {"idle", "open", "ack", "dead"}]
  /\ wr.parent \in [Writers -> 0..MaxSeq]
  /\ wr.high \in [Writers -> 0..MaxSeq]
  /\ wr.e1 \in [Writers -> 0..MaxUid]
  /\ wr.e2 \in [Writers -> 0..MaxUid]
  /\ wr.unxt \in [Writers -> 1..4]
  /\ wr.kindD \in [Writers -> {"snapshot", "delta"}]
  /\ wr.b1 \in [Writers -> 0..MaxUid]
  /\ wr.b2 \in [Writers -> 0..MaxUid]
  /\ wr.tok \in [Writers -> 0..MaxSeq]
  /\ st.blobS \in [Msgs -> BOOLEAN]
  /\ st.blobV \in [Msgs -> BOOLEAN]
  /\ st.blobEver \in [Msgs -> BOOLEAN]
  /\ st.dataS \in [Writers -> BOOLEAN]
  /\ st.dataV \in [Writers -> BOOLEAN]
  /\ st.confS \in [Writers -> BOOLEAN]
  /\ st.confV \in [Writers -> BOOLEAN]
  /\ st.writtenD \in [Writers -> {0, MaxNow}]
  /\ st.writtenC \in [Writers -> {0, MaxNow}]
  /\ cm.phase \in {"off", "open", "done", "dead"}
  /\ cm.parent \in 0..MaxSeq
  /\ cm.seq \in 0..MaxSeq
  /\ cm.e1 \in 0..MaxUid
  /\ cm.e2 \in 0..MaxUid
  /\ cm.unxt \in 1..4
  /\ cm.tok \in 0..MaxSeq
  /\ cm.written \in {0, MaxNow}
  /\ cm.cwritten \in {0, MaxNow}
  /\ cm.s \in BOOLEAN
  /\ cm.v \in BOOLEAN
  /\ cm.confS \in BOOLEAN
  /\ cm.confV \in BOOLEAN
  /\ ptr \in {"none", "w1", "w2"}
  /\ now \in {0, MaxNow}
  /\ rd.saw \in BOOLEAN
  /\ rd.s1 \in 0..MaxUid
  /\ rd.s2 \in 0..MaxUid
  /\ rd.pinOn \in BOOLEAN
  /\ rd.pinT \in {0, MaxNow}
  /\ rd.p1 \in 0..MaxUid
  /\ rd.p2 \in 0..MaxUid
  /\ gh.serverPuts = 0
  /\ gh.blobsDeleted = 0
  /\ gh.prunedD \in [Writers -> BOOLEAN]
  /\ gh.prunedC \in [Writers -> BOOLEAN]
  /\ gh.pNowD \in [Writers -> {0, MaxNow}]
  /\ gh.pNowC \in [Writers -> {0, MaxNow}]
  /\ gh.retAtD \in [Writers -> 0..MaxSeq]
  /\ gh.retAtC \in [Writers -> 0..MaxSeq]
  /\ gh.prunedCS \in BOOLEAN
  /\ gh.prunedCC \in BOOLEAN
  /\ gh.pNowCS \in {0, MaxNow}
  /\ gh.pNowCC \in {0, MaxNow}
  /\ gh.retAtCS \in 0..MaxSeq
  /\ gh.retAtCC \in 0..MaxSeq
  /\ gh.cov1D \in [Writers -> BOOLEAN]
  /\ gh.cov2D \in [Writers -> BOOLEAN]
  /\ gh.cov1C \in [Writers -> BOOLEAN]
  /\ gh.cov2C \in [Writers -> BOOLEAN]
  /\ gh.cov1CS \in BOOLEAN
  /\ gh.cov2CS \in BOOLEAN
  /\ gh.cov1CC \in BOOLEAN
  /\ gh.cov2CC \in BOOLEAN

NoIncomplete ==
  /\ (View.w1 = 0 \/ st.blobV[1])
  /\ (View.w2 = 0 \/ st.blobV[2])

ChainUid ==
  /\ \A m \in StoredMans : m.uidv = 1
  /\ \A w \in Writers :
       wr.phase[w] # "idle" =>
         UidOK(wr.e1[w], wr.e2[w], wr.unxt[w], wr.b1[w], wr.b2[w])
  /\ cm.s =>
       /\ cm.e1 # cm.e2 \/ cm.e1 = 0 \/ cm.e2 = 0
       /\ (cm.e1 = 0 \/ (1 <= cm.e1 /\ cm.e1 < cm.unxt))
       /\ (cm.e2 = 0 \/ (1 <= cm.e2 /\ cm.e2 < cm.unxt))
       /\ cm.e1 # 0 \/ cm.e2 # 0

UidValid == \A m \in StoredMans : m.uidv = 1

\* The served uid is the stored uid. uidnext stays the manifest value.
\* bad means a served uid is not below that uidnext. The model does not
\* raise uidnext to one past the highest uid.
ServedIsStored ==
  /\ View.w1 = View.s1
  /\ View.w2 = View.s2
  /\ View.unxt = TipUnxt
  /\ View.uidv = TipUidv
  /\ View.bad = ( (View.w1 # 0 /\ View.w1 >= View.unxt)
                  \/ (View.w2 # 0 /\ View.w2 >= View.unxt) )

\* A seen id may leave. A remaining id keeps its uid.
\* Reorder may reveal an older key. That case is outside this rule.
MsgStable ==
  rd.saw =>
    /\ \/ Reorder
       \/ rd.s1 = 0
       \/ View.w1 = 0
       \/ View.w1 = rd.s1
    /\ \/ Reorder
       \/ rd.s2 = 0
       \/ View.w2 = 0
       \/ View.w2 = rd.s2

ServerNoWrite == gh.serverPuts = 0

BlobsKept ==
  /\ gh.blobsDeleted = 0
  /\ \A i \in Msgs : st.blobEver[i] => st.blobS[i]

ForkDetected ==
  (ShareParent \/ ShareConfirm \/ OffChain) => View.fork

\* One root snapshot, its confirm, one later snapshot, and that snapshot's
\* confirm. A snapshot that omits an id is not a fork.
ChainStays ==
  \A root, c, s, stamp \in VisibleComplete :
    (/\ VisibleComplete = {root, c, s, stamp}
     /\ root.kind = "snapshot"
     /\ c.kind = "confirm"
     /\ s.kind = "snapshot"
     /\ stamp.kind = "confirm"
     /\ c.parent = root.seq
     /\ s.parent = root.seq
     /\ stamp.parent = s.seq
     /\ c.seq < s.seq
     /\ ~ ShareParent
     /\ ~ ShareConfirm
     /\ ~ OffChain
     /\ ~ WalkFrom.multi)
    => /\ View.fork = FALSE
       /\ Resume.kind = "token"
       /\ Resume.seq = stamp.seq
       /\ Resume.tok = stamp.tok

TwoConfirmFork ==
  (\E a, b \in VisibleComplete :
      /\ a # b
      /\ a.kind = "confirm"
      /\ b.kind = "confirm"
      /\ a.parent = b.parent)
    => View.fork = TRUE

TwoConfirmToken ==
  (\E a, b \in Cand :
      /\ a # b
      /\ a.kind = "confirm"
      /\ b.kind = "confirm"
      /\ a.parent = b.parent)
    => Resume.kind = "fork"

TwoSnapFork ==
  (\E a, b \in Cand :
      /\ a # b
      /\ a.kind = "snapshot"
      /\ b.kind = "snapshot"
      /\ a.parent = b.parent)
    => /\ Resume.kind = "fork"
       /\ View.fork = TRUE

\* The delta poisons resume only when the confirm is still a candidate.
\* A pruned parent drops that confirm. The view still forks when the
\* delta and the snapshot are both confirmed.
DeltaOnChain ==
  \A p \in 0..MaxSeq :
    LET cs == ConfirmsAt(p) \cap Cand
        ss == SnapsWithChild(p)
        ds == DeltasWithChild(p)
    IN IF /\ Cardinality(cs) = 1
          /\ Cardinality(ss) = 1
          /\ ds # {}
          /\ (CHOOSE m \in ss : TRUE).seq > (CHOOSE m \in cs : TRUE).seq
       THEN Resume.kind = "fork" /\ View.fork = TRUE
       ELSE TRUE

\* cov* is the retained snapshot's message set at prune time.
\* A pruned manifest's messages are a subset of that set.
PruneSafe ==
  /\ \A w \in Writers :
       /\ gh.prunedD[w] =>
            /\ ~ st.dataS[w]
            /\ ~ st.dataV[w]
            /\ gh.pNowD[w] - st.writtenD[w] > Retention
            /\ wr.high[w] + 1 < gh.retAtD[w]
            /\ (wr.e1[w] = 0 \/ gh.cov1D[w])
            /\ (wr.e2[w] = 0 \/ gh.cov2D[w])
       /\ gh.prunedC[w] =>
            /\ ~ st.confS[w]
            /\ ~ st.confV[w]
            /\ gh.pNowC[w] - st.writtenC[w] > Retention
            /\ wr.high[w] + 2 < gh.retAtC[w]
            /\ (wr.e1[w] = 0 \/ gh.cov1C[w])
            /\ (wr.e2[w] = 0 \/ gh.cov2C[w])
  /\ gh.prunedCS =>
       /\ ~ cm.s
       /\ ~ cm.v
       /\ gh.pNowCS - cm.written > Retention
       /\ cm.seq < gh.retAtCS
       /\ (cm.e1 = 0 \/ gh.cov1CS)
       /\ (cm.e2 = 0 \/ gh.cov2CS)
  /\ gh.prunedCC =>
       /\ ~ cm.confS
       /\ ~ cm.confV
       /\ gh.pNowCC - cm.cwritten > Retention
       /\ cm.seq + 1 < gh.retAtCC
       /\ (cm.e1 = 0 \/ gh.cov1CC)
       /\ (cm.e2 = 0 \/ gh.cov2CC)

\* A young pin may lose an id that the newest snapshot omits.
\* A member that the snapshot still holds stays in the view.
PinOk ==
  \/ ~ rd.pinOn
  \/ now - rd.pinT >= MaxPin
  \/ /\ (rd.p1 = 0 \/ View.w1 # 0 \/ (HasSnap /\ Newest.e1 = 0))
     /\ (rd.p2 = 0 \/ View.w2 # 0 \/ (HasSnap /\ Newest.e2 = 0))
     /\ ((HasSnap /\ Newest.e1 # 0) => View.w1 # 0)
     /\ ((HasSnap /\ Newest.e2 # 0) => View.w2 # 0)

RetentionWindow == Retention > MaxPin

StateNeverAheadOfData ==
  /\ PullFile = "none"
  /\ \A w \in Writers :
       (st.confS[w] /\ st.dataS[w]) =>
         /\ BlobsHeld(WData(w))
         /\ wr.tok[w] = wr.high[w] + 2
         /\ WConf(w).tok = wr.tok[w]
         /\ wr.kindD[w] = "snapshot" => WData(w).tok = wr.tok[w]
         /\ wr.kindD[w] = "delta" => WData(w).tok = 0
  /\ (cm.confS /\ cm.s) =>
       /\ BlobsHeld(CData)
       /\ cm.tok = cm.seq + 1
       /\ CData.tok = cm.tok
       /\ CConf.tok = cm.tok
  /\ CandShare => Resume.kind = "fork"
  /\ Resume.kind = "token" =>
       /\ Resume.tok # 0
       /\ ResumePick \in Cand
       /\ ResumePick.tok = Resume.tok
       /\ ResumePick.seq = Resume.seq
       /\ \/ /\ ResumePick.kind = "confirm"
             /\ ParentData(ResumePick)
             /\ \E p \in StoredMans :
                  p.part = "data" /\ p.seq = ResumePick.parent /\ BlobsHeld(p)
          \/ /\ ResumePick.kind = "snapshot"
             /\ IsConfirmed(ResumePick)
             /\ \E p \in StoredMans : p = ResumePick /\ BlobsHeld(p)
  /\ \A a, b \in Writers :
       (a # b /\ st.confS[a] /\ st.confS[b]) =>
         WConf(a).tie # WConf(b).tie

Init ==
  /\ wr = [ phase |-> [w \in Writers |-> "idle"],
            parent |-> [w \in Writers |-> 0],
            high |-> [w \in Writers |-> 0],
            e1 |-> [w \in Writers |-> 0],
            e2 |-> [w \in Writers |-> 0],
            unxt |-> [w \in Writers |-> 1],
            kindD |-> [w \in Writers |-> "snapshot"],
            b1 |-> [w \in Writers |-> 0],
            b2 |-> [w \in Writers |-> 0],
            tok |-> [w \in Writers |-> 0] ]
  /\ st = [ blobS |-> [i \in Msgs |-> FALSE],
            blobV |-> [i \in Msgs |-> FALSE],
            blobEver |-> [i \in Msgs |-> FALSE],
            dataS |-> [w \in Writers |-> FALSE],
            dataV |-> [w \in Writers |-> FALSE],
            confS |-> [w \in Writers |-> FALSE],
            confV |-> [w \in Writers |-> FALSE],
            writtenD |-> [w \in Writers |-> 0],
            writtenC |-> [w \in Writers |-> 0] ]
  /\ cm = [ phase |-> "off",
            parent |-> 0,
            seq |-> 0,
            e1 |-> 0,
            e2 |-> 0,
            unxt |-> 1,
            tok |-> 0,
            written |-> 0,
            cwritten |-> 0,
            s |-> FALSE,
            v |-> FALSE,
            confS |-> FALSE,
            confV |-> FALSE ]
  /\ ptr = "none"
  /\ now = 0
  /\ rd = [ saw |-> FALSE, s1 |-> 0, s2 |-> 0,
            pinOn |-> FALSE, pinT |-> 0, p1 |-> 0, p2 |-> 0 ]
  /\ gh = [ serverPuts |-> 0,
            blobsDeleted |-> 0,
            prunedD |-> [w \in Writers |-> FALSE],
            prunedC |-> [w \in Writers |-> FALSE],
            pNowD |-> [w \in Writers |-> 0],
            pNowC |-> [w \in Writers |-> 0],
            retAtD |-> [w \in Writers |-> 0],
            retAtC |-> [w \in Writers |-> 0],
            prunedCS |-> FALSE,
            prunedCC |-> FALSE,
            pNowCS |-> 0,
            pNowCC |-> 0,
            retAtCS |-> 0,
            retAtCC |-> 0,
            cov1D |-> [w \in Writers |-> FALSE],
            cov2D |-> [w \in Writers |-> FALSE],
            cov1C |-> [w \in Writers |-> FALSE],
            cov2C |-> [w \in Writers |-> FALSE],
            cov1CS |-> FALSE,
            cov2CS |-> FALSE,
            cov1CC |-> FALSE,
            cov2CC |-> FALSE ]

Spec == Init /\ [][Next]_vars

=============================================================================
