/- Sorted unique lists for sequence-set results. -/

namespace Peekbox

def insert (x : Nat) : List Nat → List Nat
  | [] => [x]
  | y :: ys =>
    if x < y then
      x :: y :: ys
    else if x = y then
      y :: ys
    else
      y :: insert x ys

def sortUnique (xs : List Nat) : List Nat :=
  xs.foldl (fun acc a => insert a acc) []

theorem mem_insert (x a : Nat) (ys : List Nat) :
    a ∈ insert x ys ↔ a = x ∨ a ∈ ys := by
  induction ys with
  | nil => simp [insert]
  | cons y ys ih =>
    unfold insert
    split
    · simp
    · split
      · subst ‹x = y›
        simp
      · rw [List.mem_cons, List.mem_cons, ih]
        constructor
        · intro h
          rcases h with rfl | rfl | h
          · exact Or.inr (Or.inl rfl)
          · exact Or.inl rfl
          · exact Or.inr (Or.inr h)
        · intro h
          rcases h with rfl | rfl | h
          · exact Or.inr (Or.inl rfl)
          · exact Or.inl rfl
          · exact Or.inr (Or.inr h)

theorem insert_pairwise (x : Nat) (ys : List Nat) (h : ys.Pairwise (· < ·)) :
    (insert x ys).Pairwise (· < ·) := by
  induction ys with
  | nil => simp [insert]
  | cons y ys ih =>
    have hcons := (List.pairwise_cons).mp h
    unfold insert
    split
    · rename_i hlt
      rw [List.pairwise_cons]
      refine ⟨?_, h⟩
      intro a ha
      rcases List.mem_cons.mp ha with rfl | ha
      · exact hlt
      · exact Nat.lt_trans hlt (hcons.1 a ha)
    · split
      · simpa using h
      · rename_i hlt hne
        have hyx : y < x := by omega
        rw [List.pairwise_cons]
        constructor
        · intro a ha
          rw [mem_insert] at ha
          rcases ha with rfl | ha
          · exact hyx
          · exact hcons.1 a ha
        · exact ih hcons.2

theorem sortUnique_pairwise (xs : List Nat) :
    (sortUnique xs).Pairwise (· < ·) := by
  unfold sortUnique
  suffices ∀ acc, acc.Pairwise (· < ·) →
      (xs.foldl (fun acc a => insert a acc) acc).Pairwise (· < ·) by
    exact this [] (by simp)
  intro acc hacc
  induction xs generalizing acc with
  | nil => simpa using hacc
  | cons x xs ih =>
    rw [List.foldl_cons]
    exact ih _ (insert_pairwise x acc hacc)

theorem mem_sortUnique (a : Nat) (xs : List Nat) :
    a ∈ sortUnique xs ↔ a ∈ xs := by
  unfold sortUnique
  suffices ∀ acc, a ∈ xs.foldl (fun acc x => insert x acc) acc ↔ a ∈ acc ∨ a ∈ xs by
    simpa using this []
  intro acc
  induction xs generalizing acc with
  | nil => simp
  | cons x xs ih =>
    rw [List.foldl_cons, ih, mem_insert]
    constructor
    · intro h
      rcases h with (hx | hacc) | hxs
      · exact Or.inr (List.mem_cons.mpr (Or.inl hx))
      · exact Or.inl hacc
      · exact Or.inr (List.mem_cons.mpr (Or.inr hxs))
    · intro h
      rcases h with hacc | hmem
      · exact Or.inl (Or.inr hacc)
      · rcases List.mem_cons.mp hmem with hx | hxs
        · exact Or.inl (Or.inl hx)
        · exact Or.inr hxs 


end Peekbox
