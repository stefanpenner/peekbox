/- `uidOf` is `peekbox_store::seqmap::uid_of`.
   `seqOf` is `peekbox_store::seqmap::seq_of`. -/

namespace Peekbox

def uidOf (uids : List Nat) (seq : Nat) : Option Nat :=
  if seq = 0 then none else uids[seq - 1]?

def seqOf (uids : List Nat) (uid : Nat) : Option Nat :=
  (uids.idxOf? uid).map (fun i => i + 1)

theorem uidOf_zero (uids : List Nat) : uidOf uids 0 = none := by
  simp [uidOf]

theorem uidOf_of_range (uids : List Nat) (seq : Nat)
    (h1 : 1 ≤ seq) (h2 : seq ≤ uids.length) :
    uidOf uids seq = some (uids[seq - 1]'(by omega)) := by
  have hne : seq ≠ 0 := by omega
  have hlt : seq - 1 < uids.length := by omega
  unfold uidOf
  simp [hne]

theorem uidOf_oob (uids : List Nat) (seq : Nat) (h : uids.length < seq) :
    uidOf uids seq = none := by
  have hne : seq ≠ 0 := by omega
  unfold uidOf
  simp [hne]
  omega

theorem seqOf_get (uids : List Nat) (seq : Nat)
    (h1 : 1 ≤ seq) (h2 : seq ≤ uids.length) (hnd : uids.Nodup) :
    seqOf uids (uids[seq - 1]'(by omega)) = some seq := by
  have hi : seq - 1 < uids.length := by omega
  unfold seqOf
  have hidx : uids.idxOf? (uids[seq - 1]'hi) = some (seq - 1) := by
    rw [List.idxOf?_eq_some_iff]
    refine ⟨hi, rfl, ?_⟩
    intro j hj heq
    have hj' : j < uids.length := Nat.lt_trans hj hi
    have := hnd.eq_of_getElem_eq hj' hi heq
    omega
  rw [hidx]
  simp
  omega

theorem uidOf_seqOf (uids : List Nat) (uid : Nat) (h : uid ∈ uids) :
    ∃ seq, seqOf uids uid = some seq ∧ uidOf uids seq = some uid ∧
      1 ≤ seq ∧ seq ≤ uids.length := by
  obtain ⟨i, hi⟩ := Option.isSome_iff_exists.mp (List.isSome_idxOf?.mpr h)
  have hspec := List.idxOf?_eq_some_iff.mp hi
  obtain ⟨hlen, helem, _⟩ := hspec
  refine ⟨i + 1, ?_, ?_, ?_, ?_⟩
  · simp [seqOf, hi]
  · have h1 : 1 ≤ i + 1 := by omega
    have h2 : i + 1 ≤ uids.length := by omega
    rw [uidOf_of_range uids (i + 1) h1 h2]
    have : (i + 1) - 1 = i := by omega
    simp [this, helem]
  · omega
  · omega

theorem seqOf_absent (uids : List Nat) (uid : Nat) (h : uid ∉ uids) :
    seqOf uids uid = none := by
  simp [seqOf, List.idxOf?_eq_none_iff.mpr h]

/-- On one snapshot, `uid_of` and `seq_of` are inverses.
    The hypothesis is strict order, so the uid list is sorted and unique. -/
theorem seqmap_bijection (uids : List Nat) (hs : uids.Pairwise (· < ·)) :
    (∀ seq, 1 ≤ seq ∧ seq ≤ uids.length →
      ∃ uid, uidOf uids seq = some uid ∧ seqOf uids uid = some seq ∧ uid ∈ uids) ∧
    (∀ uid, uid ∈ uids →
      ∃ seq, seqOf uids uid = some seq ∧ uidOf uids seq = some uid ∧
        1 ≤ seq ∧ seq ≤ uids.length) := by
  have hnd : uids.Nodup := hs.imp fun hlt => Nat.ne_of_lt hlt
  refine ⟨?_, ?_⟩
  · intro seq hseq
    have hget := uidOf_of_range uids seq hseq.1 hseq.2
    have hback := seqOf_get uids seq hseq.1 hseq.2 hnd
    refine ⟨uids[seq - 1]'(by omega), hget, hback, ?_⟩
    exact List.mem_iff_getElem.mpr ⟨seq - 1, by omega, rfl⟩
  · intro uid hmem
    exact uidOf_seqOf uids uid hmem

def bijectionUids : List Nat := [1, 5, 9]

theorem bijection_vector :
    uidOf bijectionUids 1 = some 1 ∧
    uidOf bijectionUids 2 = some 5 ∧
    uidOf bijectionUids 3 = some 9 ∧
    uidOf bijectionUids 0 = none ∧
    uidOf bijectionUids 4 = none ∧
    seqOf bijectionUids 5 = some 2 ∧
    seqOf bijectionUids 2 = none := by
  decide

end Peekbox
