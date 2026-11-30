/- The wire uid is the stored uid. It is not a hash. -/

namespace Peekbox

def wireUid (stored : Nat) : Nat :=
  stored

def covers (uidnext : Nat) (uids : List Nat) : Bool :=
  uids.all fun u => decide (u < uidnext)

structure Row where
  uid : Nat
  flags : Nat

def applyFlag (row : Row) (flags : Nat) : Row :=
  { row with flags := flags }

theorem wireUid_eq_stored (stored : Nat) :
    wireUid stored = stored := rfl

theorem applyFlag_keeps_uid (row : Row) (flags : Nat) :
    (applyFlag row flags).uid = row.uid := rfl

theorem served_uid_is_stored (row : Row) :
    wireUid row.uid = row.uid := rfl

theorem covers_10_11 : covers 12 [10, 11] = true := by
  decide

theorem covers_rejects_equal : covers 10 [10] = false := by
  decide

theorem covers_iff (uidnext : Nat) (uids : List Nat) :
    covers uidnext uids = true ↔ ∀ u ∈ uids, u < uidnext := by
  unfold covers
  simp [List.all_eq_true, decide_eq_true_eq]

theorem same_input_same_uid (uid : Nat) :
    wireUid uid = wireUid uid := rfl

end Peekbox
