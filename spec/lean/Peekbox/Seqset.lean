/- `parseSet` is `peekbox_imap::seqset::parse_set`.
   `resolveSequence` is `peekbox_imap::seqset::resolve_sequence`.
   `resolveUids` is `peekbox_imap::seqset::resolve_uids`. -/

import Peekbox.Sort
import Peekbox.Seqmap

namespace Peekbox

def u32Max : Nat := 4294967295

inductive Bound where
  | num : Nat → Bound
  | star : Bound
deriving DecidableEq, Repr

inductive SeqRange where
  | one : Bound → SeqRange
  | span : Bound → Bound → SeqRange
deriving DecidableEq, Repr

def digitVal (c : Char) : Option Nat :=
  if decide ('0' ≤ c ∧ c ≤ '9') then some (c.toNat - '0'.toNat) else none

def parseDigits (acc : Nat) : List Char → Option (Nat × List Char)
  | [] => some (acc, [])
  | c :: cs =>
    match digitVal c with
    | some d =>
      let acc' := acc * 10 + d
      if acc' ≤ u32Max then parseDigits acc' cs else none
    | none => some (acc, c :: cs)

def parseBound : List Char → Option (Bound × List Char)
  | [] => none
  | '*' :: cs => some (.star, cs)
  | c :: cs =>
    match digitVal c with
    | some d =>
      if d = 0 then none
      else (parseDigits d cs).map fun (n, rest) => (.num n, rest)
    | none => none

def parseItem (cs : List Char) : Option (SeqRange × List Char) := do
  let (b1, rest) ← parseBound cs
  match rest with
  | ':' :: rest2 =>
    let (b2, rest3) ← parseBound rest2
    pure (.span b1 b2, rest3)
  | _ => pure (.one b1, rest)

def parseItemsGo : Nat → List Char → Option (List SeqRange)
  | 0, _ => none
  | fuel + 1, cs => do
    let (r, rest) ← parseItem cs
    match rest with
    | [] => pure [r]
    | ',' :: rest2 =>
      if rest2.isEmpty then none
      else
        let rs ← parseItemsGo fuel rest2
        pure (r :: rs)
    | _ => none

def parseSet (cs : List Char) : Option (List SeqRange) :=
  if cs.isEmpty then none else parseItemsGo (cs.length + 1) cs

def evalBound (count : Nat) : Bound → Option Nat
  | .star => if count = 0 then none else some count
  | .num k => some k

def clipLo (x y : Nat) : Nat := max (min x y) 1

def clipHi (x y count : Nat) : Nat := min (max x y) count

def clipRange (x y count : Nat) : List Nat :=
  if clipLo x y ≤ clipHi x y count then
    List.range' (clipLo x y) (clipHi x y count + 1 - clipLo x y)
  else
    []

def expandSeq (count : Nat) : SeqRange → List Nat
  | .one b =>
    match evalBound count b with
    | none => []
    | some k => if decide (1 ≤ k ∧ k ≤ count) then [k] else []
  | .span a b =>
    match evalBound count a, evalBound count b with
    | some x, some y => clipRange x y count
    | _, _ => []

def resolveSequence (ranges : List SeqRange) (count : Nat) : List Nat :=
  sortUnique (ranges.flatMap (expandSeq count))

def evalUid (uids : List Nat) : Bound → Option Nat
  | .star => uids.getLast?
  | .num k => some k

def inUidRange (uids : List Nat) (x y : Nat) : List Nat :=
  uids.filter fun u => decide (min x y ≤ u ∧ u ≤ max x y)

def expandUids (uids : List Nat) : SeqRange → List Nat
  | .one b =>
    match evalUid uids b with
    | none => []
    | some k => if uids.contains k then [k] else []
  | .span a b =>
    match evalUid uids a, evalUid uids b with
    | some x, some y => inUidRange uids x y
    | _, _ => []

def resolveUids (ranges : List SeqRange) (uids : List Nat) : List Nat :=
  sortUnique (ranges.flatMap (expandUids uids))

theorem clipRange_bounds {x y count n : Nat} (h : n ∈ clipRange x y count) :
    1 ≤ n ∧ n ≤ count := by
  unfold clipRange at h
  split at h
  · rename_i hle
    rw [List.mem_range'_1] at h
    have hlo : 1 ≤ clipLo x y := Nat.le_max_right _ _
    have hhi : clipHi x y count ≤ count := Nat.min_le_right _ _
    omega
  · simp at h

theorem clipRange_zero (x y : Nat) : clipRange x y 0 = [] := by
  unfold clipRange
  have hhi : clipHi x y 0 = 0 := by simp [clipHi]
  have hlo : 1 ≤ clipLo x y := Nat.le_max_right _ _
  simp [hhi]
  intro hle
  omega

theorem expandSeq_bounds (count : Nat) (r : SeqRange) (n : Nat)
    (h : n ∈ expandSeq count r) : 1 ≤ n ∧ n ≤ count := by
  cases r with
  | one b =>
    cases b with
    | star =>
      simp [expandSeq, evalBound] at h
      split at h <;> simp_all
    | num k =>
      simp [expandSeq, evalBound] at h
      rcases h with ⟨hk, rfl⟩
      exact hk
  | span a b =>
    cases ha : evalBound count a <;> cases hb : evalBound count b <;>
      simp [expandSeq, ha, hb] at h
    · exact clipRange_bounds h

theorem expandSeq_zero (r : SeqRange) : expandSeq 0 r = [] := by
  cases r with
  | one b =>
    cases b with
    | star => simp [expandSeq, evalBound]
    | num k =>
      simp [expandSeq, evalBound]
      intro h
      omega
  | span a b =>
    cases ha : evalBound 0 a <;> cases hb : evalBound 0 b <;>
      simp [expandSeq, ha, hb, clipRange_zero]

theorem flatMap_expand_zero (ranges : List SeqRange) :
    ranges.flatMap (expandSeq 0) = [] := by
  induction ranges with
  | nil => simp
  | cons r rs ih => simp [expandSeq_zero, ih]

theorem resolveSequence_count_zero (ranges : List SeqRange) :
    resolveSequence ranges 0 = [] := by
  simp [resolveSequence, flatMap_expand_zero, sortUnique]

theorem resolveSequence_strict (ranges : List SeqRange) (count : Nat) :
    (resolveSequence ranges count).Pairwise (· < ·) :=
  sortUnique_pairwise _

theorem resolveSequence_in_mailbox (ranges : List SeqRange) (count n : Nat)
    (h : n ∈ resolveSequence ranges count) : 1 ≤ n ∧ n ≤ count := by
  unfold resolveSequence at h
  rw [mem_sortUnique] at h
  rw [List.mem_flatMap] at h
  obtain ⟨r, _, hr⟩ := h
  exact expandSeq_bounds count r n hr

theorem resolveSequence_star {n : Nat} (hn : 1 ≤ n) :
    resolveSequence [.one .star] n = [n] := by
  have hne : n ≠ 0 := by omega
  simp [resolveSequence, expandSeq, evalBound, hne, hn, sortUnique, insert]

theorem clipLo_comm (x y : Nat) : clipLo x y = clipLo y x := by
  simp [clipLo, Nat.min_comm]

theorem clipHi_comm (x y count : Nat) : clipHi x y count = clipHi y x count := by
  simp [clipHi, Nat.max_comm]

theorem clipRange_comm (x y count : Nat) : clipRange x y count = clipRange y x count := by
  simp [clipRange, clipLo_comm, clipHi_comm]

theorem resolveSequence_swap (a b : Bound) (count : Nat) :
    resolveSequence [.span a b] count = resolveSequence [.span b a] count := by
  unfold resolveSequence expandSeq
  cases ha : evalBound count a <;> cases hb : evalBound count b <;>
    simp [ha, hb, clipRange_comm, sortUnique]

theorem expandUids_mem (uids : List Nat) (r : SeqRange) (n : Nat)
    (h : n ∈ expandUids uids r) : n ∈ uids := by
  cases r with
  | one b =>
    cases b with
    | star =>
      simp [expandUids, evalUid] at h
      split at h <;> simp_all
    | num k =>
      simp [expandUids, evalUid] at h
      rcases h with ⟨hk, rfl⟩
      exact hk
  | span a b =>
    cases ha : evalUid uids a <;> cases hb : evalUid uids b <;>
      simp [expandUids, ha, hb, inUidRange] at h
    · exact h.1

theorem resolveUids_subset (ranges : List SeqRange) (uids : List Nat) (n : Nat)
    (h : n ∈ resolveUids ranges uids) : n ∈ uids := by
  unfold resolveUids at h
  rw [mem_sortUnique, List.mem_flatMap] at h
  obtain ⟨r, _, hr⟩ := h
  exact expandUids_mem uids r n hr

theorem resolveUids_strict (ranges : List SeqRange) (uids : List Nat) :
    (resolveUids ranges uids).Pairwise (· < ·) :=
  sortUnique_pairwise _

theorem expandUids_nil (r : SeqRange) : expandUids [] r = [] := by
  cases r with
  | one b =>
    cases b <;> simp [expandUids, evalUid]
  | span a b =>
    cases ha : evalUid [] a <;> cases hb : evalUid [] b <;>
      simp [expandUids, ha, hb, inUidRange]

theorem resolveUids_empty (ranges : List SeqRange) : resolveUids ranges [] = [] := by
  unfold resolveUids
  have : ranges.flatMap (expandUids []) = [] := by
    induction ranges with
    | nil => simp
    | cons r rs ih => simp [expandUids_nil, ih]
  simp [this, sortUnique]

theorem resolveUids_absent (uids : List Nat) (k : Nat) (h : k ∉ uids) :
    resolveUids [.one (.num k)] uids = [] := by
  simp [resolveUids, expandUids, evalUid, List.contains_eq_mem, h, sortUnique]

theorem parseSet_empty : parseSet [] = none := by
  simp [parseSet]

theorem parseBound_zero (cs : List Char) : parseBound ('0' :: cs) = none := by
  simp [parseBound, digitVal]

theorem parseDigits_exceeds (acc : Nat) (c : Char) (d : Nat) (cs : List Char)
    (hd : digitVal c = some d) (h : u32Max < acc * 10 + d) :
    parseDigits acc (c :: cs) = none := by
  unfold parseDigits
  simp only [hd]
  rw [ite_eq_right (by omega : ¬ acc * 10 + d ≤ u32Max)]

theorem parseSet_above_u32Max :
    parseSet ['4', '2', '9', '4', '9', '6', '7', '2', '9', '6'] = none := by
  decide

def seqUids : List Nat := [10, 20, 30]

private def seqOfParsed (text : List Char) (count : Nat) : Option (List Nat) :=
  (parseSet text).map (fun rs => resolveSequence rs count)

private def uidOfParsed (text : List Char) (uids : List Nat) : Option (List Nat) :=
  (parseSet text).map (fun rs => resolveUids rs uids)

private def uidsAt (seqs : List Nat) : List Nat :=
  seqs.filterMap (uidOf seqUids)

theorem seqset_vector :
    seqOfParsed ['1', ',', '3'] 3 = some [1, 3] ∧
    uidsAt [1, 3] = [10, 30] ∧
    seqOfParsed ['3', ':', '1'] 3 = some [1, 2, 3] ∧
    seqOfParsed ['*'] 3 = some [3] ∧
    uidOfParsed ['*'] seqUids = some [30] ∧
    seqOfParsed ['2', ':', '*'] 3 = some [2, 3] ∧
    seqOfParsed ['*'] 0 = some [] ∧
    uidOfParsed ['3', '0', ':', '1', '0'] seqUids = some [10, 20, 30] ∧
    uidOfParsed ['1', '5'] seqUids = some [] ∧
    uidOfParsed ['*'] [] = some [] ∧
    parseSet ['0'] = none ∧
    parseSet ['1', ':'] = none ∧
    parseSet [] = none ∧
    parseSet ['1', ','] = none ∧
    parseSet ['1', ',', ',', '2'] = none := by
  decide

end Peekbox
