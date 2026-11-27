/- `slicePartial` is `peekbox_imap::section::slice_partial`. -/

namespace Peekbox

def slicePartial (body : List α) (start : Nat) (count : Option Nat) : List α :=
  if body.length ≤ start then
    []
  else
    match count with
    | none => body.drop start
    | some n => (body.drop start).take n

theorem slicePartial_infix (body : List α) (start : Nat) (count : Option Nat) :
    slicePartial body start count <:+: body := by
  unfold slicePartial
  split
  · exact List.nil_infix
  · cases count with
    | none =>
      exact (List.drop_suffix start body).isInfix
    | some n =>
      exact List.IsInfix.trans
        (List.IsPrefix.isInfix (List.take_prefix n (body.drop start)))
        (List.IsSuffix.isInfix (List.drop_suffix start body))

theorem slicePartial_length_le (body : List α) (start : Nat) (count : Option Nat) :
    (slicePartial body start count).length ≤ body.length :=
  (slicePartial_infix body start count).length_le

theorem slicePartial_past_end (body : List α) (start : Nat) (count : Option Nat)
    (h : body.length ≤ start) : slicePartial body start count = [] := by
  simp [slicePartial, h]

theorem slicePartial_count_zero (body : List α) (start : Nat) :
    slicePartial body start (some 0) = [] := by
  unfold slicePartial
  split <;> simp

def sliceBody : List Char := ['a', 'b', 'c', 'd', 'e', 'f']

theorem slice_vector :
    slicePartial sliceBody 2 (some 2) = ['c', 'd'] ∧
    slicePartial sliceBody 2 none = ['c', 'd', 'e', 'f'] ∧
    slicePartial sliceBody 5 (some 10) = ['f'] ∧
    slicePartial sliceBody 6 (some 1) = [] ∧
    slicePartial sliceBody 0 none = ['a', 'b', 'c', 'd', 'e', 'f'] := by
  decide

end Peekbox
