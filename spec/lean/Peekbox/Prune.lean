/- `selectPrune` is `peekbox_store::prune::select_prune`.
   Age uses saturating `Nat` subtraction. -/

namespace Peekbox

structure PruneRec where
  key : List Char
  seq : Nat
  writtenUnix : Nat
deriving DecidableEq, Repr

def selectPrune (recs : List PruneRec) (retainedSeq nowUnix retentionSecs : Nat) :
    List PruneRec :=
  recs.filter fun r =>
    decide (r.seq < retainedSeq) &&
      decide (retentionSecs < nowUnix - r.writtenUnix)

theorem selectPrune_seq_lt (recs : List PruneRec) (retainedSeq nowUnix retentionSecs : Nat)
    (r : PruneRec) (h : r ∈ selectPrune recs retainedSeq nowUnix retentionSecs) :
    r.seq < retainedSeq := by
  simp only [selectPrune, List.mem_filter, Bool.and_eq_true, decide_eq_true_iff] at h
  exact h.2.1

theorem selectPrune_not_ge (recs : List PruneRec) (retainedSeq nowUnix retentionSecs : Nat)
    (r : PruneRec) (h : r ∈ selectPrune recs retainedSeq nowUnix retentionSecs) :
    ¬ retainedSeq ≤ r.seq := by
  have hlt := selectPrune_seq_lt recs retainedSeq nowUnix retentionSecs r h
  omega

def pruneRecs : List PruneRec :=
  [ { key := ['9', '-', '8', '0', '0'], seq := 9, writtenUnix := 800 }
  , { key := ['9', '-', '9', '5', '0'], seq := 9, writtenUnix := 950 }
  , { key := ['1', '0', '-', '1', '0', '0'], seq := 10, writtenUnix := 100 }
  , { key := ['1', '1', '-', '1', '0', '0'], seq := 11, writtenUnix := 100 }
  , { key := ['1', '-', '0'], seq := 1, writtenUnix := 0 } ]

theorem prune_ages : 1000 - 800 = 200 ∧ 1000 - 950 = 50 := by
  decide

theorem prune_vector :
    selectPrune pruneRecs 10 1000 100 =
      [ { key := ['9', '-', '8', '0', '0'], seq := 9, writtenUnix := 800 }
      , { key := ['1', '-', '0'], seq := 1, writtenUnix := 0 } ] := by
  decide

end Peekbox
