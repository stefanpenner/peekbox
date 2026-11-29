/- `syncState` is `peekbox_store::resume::sync_state`.
   A confirm is a candidate only when its parent is complete in the input
   and `parent < seq`. A fork result has no token.
   One confirm and one later snapshot that has a child may share a parent.
   That pair is one chain. Resume returns the highest token.
   A snapshot or a delta with no child is not a fork.
   A delta that has a child on that parent is a fork.
   A second snapshot that has a child is a fork.
   A second confirm is a fork. -/

namespace Peekbox

inductive SyncKind where
  | confirm
  | snapshot
  | delta
deriving DecidableEq, Repr

structure JmapState where
  email : List Char
  mailbox : List Char
  contact : List Char
  address : List Char
deriving DecidableEq, Repr

structure SyncRec where
  key : List Char
  seq : Nat
  parent : Nat
  kind : SyncKind
  complete : Bool
  email : List Char
  mailbox : List Char
  contact : List Char
  address : List Char
deriving DecidableEq, Repr

inductive SyncResult where
  | none
  | fork
  | token : JmapState → SyncResult
deriving DecidableEq, Repr

def stateOf (r : SyncRec) : JmapState :=
  { email := r.email, mailbox := r.mailbox, contact := r.contact, address := r.address }

def parentPresent (xs : List SyncRec) (parent : Nat) : Bool :=
  xs.any fun m => m.complete && m.seq == parent

def hasCompleteChild (xs : List SyncRec) (seq : Nat) : Bool :=
  xs.any fun m => m.complete && m.parent == seq

def isCandidate (xs : List SyncRec) (r : SyncRec) : Bool :=
  match r.kind with
  | .delta => false
  | .confirm =>
    r.complete && parentPresent xs r.parent && decide (r.parent < r.seq)
  | .snapshot =>
    r.complete && hasCompleteChild xs r.seq

def candidates (xs : List SyncRec) : List SyncRec :=
  xs.filter (isCandidate xs)

def confirmsAt (xs : List SyncRec) (parent : Nat) : List SyncRec :=
  xs.filter fun m => m.complete && m.parent == parent && m.kind == .confirm

def snapsWithChild (xs : List SyncRec) (parent : Nat) : List SyncRec :=
  xs.filter fun m =>
    m.complete && m.parent == parent && m.kind == .snapshot && hasCompleteChild xs m.seq

def deltaWithChild (xs : List SyncRec) (parent : Nat) : Bool :=
  xs.any fun m =>
    m.complete && m.parent == parent && m.kind == .delta && hasCompleteChild xs m.seq

/-- One confirm and one later snapshot. A childless row does not count. -/
def oneChain (xs : List SyncRec) (parent : Nat) : Bool :=
  let cs := confirmsAt xs parent
  let ss := snapsWithChild xs parent
  decide (cs.length = 1) && decide (ss.length = 1) && !deltaWithChild xs parent &&
    match cs, ss with
    | c :: _, s :: _ => decide (c.seq < s.seq)
    | _, _ => false

/-- Two candidates share a parent and that parent is not one chain. -/
def sharesParent (xs : List SyncRec) : Bool :=
  let cs := candidates xs
  cs.any fun a =>
    decide (2 ≤ (cs.filter fun b => b.parent == a.parent).length)
      && !oneChain xs a.parent

def lexLt : List Char → List Char → Bool
  | [], [] => false
  | [], _ => true
  | _ :: _, [] => false
  | c :: cs, d :: ds =>
    if c < d then true else if c == d then lexLt cs ds else false

def better (b r : SyncRec) : SyncRec :=
  if decide (b.seq < r.seq) then r
  else if decide (r.seq = b.seq) && lexLt r.key b.key then r
  else b

def choose (cands : List SyncRec) : Option SyncRec :=
  cands.foldl (fun acc r =>
    some (match acc with
      | none => r
      | some b => better b r)) none

def chosenCandidate (xs : List SyncRec) : Option SyncRec :=
  let cs := candidates xs
  if cs.isEmpty then none
  else if sharesParent xs then none
  else choose cs

def syncState (xs : List SyncRec) : SyncResult :=
  match chosenCandidate xs with
  | none =>
    if (candidates xs).isEmpty then .none else .fork
  | some r => .token (stateOf r)

theorem fold_choose (cands : List SyncRec) (acc : Option SyncRec) (r : SyncRec)
    (h : cands.foldl (fun acc r =>
        some (match acc with | none => r | some b => better b r)) acc = some r) :
    acc = some r ∨ r ∈ cands := by
  induction cands generalizing acc with
  | nil =>
    simp at h
    exact Or.inl h
  | cons c cs ih =>
    rw [List.foldl_cons] at h
    rcases ih _ h with heq | hm
    · cases acc with
      | none =>
        simp at heq
        exact Or.inr (by simp [heq])
      | some b =>
        simp [better] at heq
        split at heq
        · exact Or.inr (by simp [heq])
        · split at heq
          · exact Or.inr (by simp [heq])
          · exact Or.inl (by simp [heq])
    · exact Or.inr (List.mem_cons_of_mem _ hm)

theorem choose_mem (cands : List SyncRec) (r : SyncRec) (h : choose cands = some r) :
    r ∈ cands := by
  have hfold := fold_choose cands none r h
  simp at hfold
  exact hfold

theorem chosen_mem (xs : List SyncRec) (r : SyncRec) (h : chosenCandidate xs = some r) :
    r ∈ candidates xs := by
  unfold chosenCandidate at h
  by_cases hempty : (candidates xs).isEmpty
  · simp [hempty] at h
  · by_cases hshare : sharesParent xs
    · simp [hempty, hshare] at h
    · simp [hempty, hshare] at h
      exact choose_mem _ _ h

theorem isCandidate_confirm_lt (xs : List SyncRec) (r : SyncRec)
    (h : isCandidate xs r = true) (hk : r.kind = .confirm) : r.parent < r.seq := by
  simp only [isCandidate, hk] at h
  rw [Bool.and_eq_true, Bool.and_eq_true] at h
  exact decide_eq_true_iff.mp h.2

theorem isCandidate_confirm_parent (xs : List SyncRec) (r : SyncRec)
    (h : isCandidate xs r = true) (hk : r.kind = .confirm) :
    parentPresent xs r.parent = true := by
  simp only [isCandidate, hk] at h
  rw [Bool.and_eq_true, Bool.and_eq_true] at h
  exact h.1.2

theorem parentPresent_mem (xs : List SyncRec) (parent : Nat)
    (h : parentPresent xs parent = true) :
    ∃ p, p ∈ xs ∧ p.complete = true ∧ p.seq = parent := by
  simp [parentPresent, List.any_eq_true, Bool.and_eq_true, beq_iff_eq] at h
  obtain ⟨p, hp, hc, hs⟩ := h
  exact ⟨p, hp, hc, hs⟩

theorem mem_candidates_flag (xs : List SyncRec) (r : SyncRec) (h : r ∈ candidates xs) :
    isCandidate xs r = true :=
  (List.mem_filter.mp h).2

/-- A returned confirm has `parent_seq < seq`. -/
theorem syncState_confirm_parent_lt (xs : List SyncRec) (r : SyncRec)
    (h : chosenCandidate xs = some r) (hk : r.kind = .confirm) : r.parent < r.seq := by
  exact isCandidate_confirm_lt xs r (mem_candidates_flag xs r (chosen_mem xs r h)) hk

/-- A returned confirm has its parent in the input. -/
theorem syncState_confirm_parent_present (xs : List SyncRec) (r : SyncRec)
    (h : chosenCandidate xs = some r) (hk : r.kind = .confirm) :
    ∃ p, p ∈ xs ∧ p.complete = true ∧ p.seq = r.parent := by
  exact parentPresent_mem xs r.parent
    (isCandidate_confirm_parent xs r (mem_candidates_flag xs r (chosen_mem xs r h)) hk)

theorem syncState_token_chosen (xs : List SyncRec) (s : JmapState)
    (h : syncState xs = .token s) : ∃ r, chosenCandidate xs = some r ∧ stateOf r = s := by
  unfold syncState at h
  split at h
  · split at h <;> cases h
  · rename_i r hr
    cases h
    exact ⟨r, hr, rfl⟩

/-- A fork is not a token. -/
theorem syncState_fork_not_token (xs : List SyncRec) (s : JmapState) :
    syncState xs = .fork → syncState xs ≠ .token s := by
  intro h hs
  rw [h] at hs
  cases hs

theorem syncState_shares_parent_fork (xs : List SyncRec)
    (hne : (candidates xs).isEmpty = false)
    (hshare : sharesParent xs = true) : syncState xs = .fork := by
  simp [syncState, chosenCandidate, hne, hshare]

theorem syncState_shares_parent_not_token (xs : List SyncRec) (s : JmapState)
    (hne : (candidates xs).isEmpty = false)
    (hshare : sharesParent xs = true) : syncState xs ≠ .token s := by
  intro h
  have hf := syncState_shares_parent_fork xs hne hshare
  rw [hf] at h
  cases h

theorem syncState_nil : syncState [] = .none := by
  simp [syncState, chosenCandidate, candidates]

def syncRec (key : List Char) (seq parent : Nat) (kind : SyncKind)
    (email mailbox contact address : List Char) : SyncRec where
  key := key
  seq := seq
  parent := parent
  kind := kind
  complete := true
  email := email
  mailbox := mailbox
  contact := contact
  address := address

def resumeParent : SyncRec :=
  syncRec ['a'] 1 0 .delta [] [] [] []

def resumeConfirm : SyncRec :=
  syncRec ['b'] 2 1 .confirm ['s', '2'] ['m', '1'] ['c', '1'] ['a', '1']

def resumeSnapshot : SyncRec :=
  syncRec ['d'] 4 2 .snapshot ['s', '4'] ['m', '1'] ['c', '1'] ['a', '1']

def resumeChild : SyncRec :=
  syncRec ['e'] 5 4 .delta [] [] [] []

def resumeForkConfirm : SyncRec :=
  syncRec ['c'] 3 1 .confirm [] [] [] []

def resumeNewest : List SyncRec :=
  [resumeParent, resumeConfirm, resumeSnapshot, resumeChild]

def resumeFork : List SyncRec :=
  resumeNewest ++ [resumeForkConfirm]

def resumeDelta : List SyncRec :=
  [resumeParent]

def resumeToken : JmapState :=
  { email := ['s', '4'], mailbox := ['m', '1'], contact := ['c', '1'], address := ['a', '1'] }

theorem resume_vector :
    syncState resumeNewest = .token resumeToken ∧
    syncState resumeFork = .fork ∧
    syncState resumeDelta = .none ∧
    syncState [] = .none := by
  decide

def resumeConfirmToken : JmapState :=
  { email := ['s', '2'], mailbox := ['m', '1'], contact := ['c', '1'], address := ['a', '1'] }

theorem resume_confirm_only :
    syncState [resumeParent, resumeConfirm] = .token resumeConfirmToken ∧
    resumeConfirm.parent < resumeConfirm.seq := by
  decide

def chainRoot : SyncRec :=
  syncRec ['a'] 1 0 .snapshot ['s', '1'] ['m', '1'] ['c', '1'] ['a', '1']

def chainConfirm : SyncRec :=
  syncRec ['b'] 2 1 .confirm ['s', '2'] ['m', '1'] ['c', '1'] ['a', '1']

def chainSnap : SyncRec :=
  syncRec ['c'] 3 1 .snapshot ['s', '3'] ['m', '1'] ['c', '1'] ['a', '1']

def chainStamp : SyncRec :=
  syncRec ['d'] 4 3 .confirm ['s', '4'] ['m', '1'] ['c', '1'] ['a', '1']

def chainRows : List SyncRec :=
  [chainRoot, chainConfirm, chainSnap, chainStamp]

def chainToken : JmapState :=
  { email := ['s', '4'], mailbox := ['m', '1'], contact := ['c', '1'], address := ['a', '1'] }

/-- One confirm and one later snapshot are one chain. Resume returns the highest token. -/
theorem chain_returns_highest_token :
    syncState chainRows = .token chainToken := by
  decide

def chainSecondConfirm : SyncRec :=
  syncRec ['e'] 5 1 .confirm ['s', '5'] ['m', '1'] ['c', '1'] ['a', '1']

def chainSecondSnap : SyncRec :=
  syncRec ['f'] 6 1 .snapshot ['s', '6'] ['m', '1'] ['c', '1'] ['a', '1']

def chainSecondChild : SyncRec :=
  syncRec ['g'] 7 6 .delta [] [] [] []

def chainDelta : SyncRec :=
  syncRec ['h'] 8 1 .delta [] [] [] []

def chainDeltaChild : SyncRec :=
  syncRec ['i'] 9 8 .confirm ['s', '9'] ['m', '1'] ['c', '1'] ['a', '1']

def chainLooseSnap : SyncRec :=
  syncRec ['j'] 5 1 .snapshot ['s', 'x'] ['m', '1'] ['c', '1'] ['a', '1']

def chainLooseDelta : SyncRec :=
  syncRec ['k'] 5 1 .delta [] [] [] []

theorem second_confirm_is_fork :
    syncState (chainRows ++ [chainSecondConfirm]) = .fork := by
  decide

theorem second_snapshot_is_fork :
    syncState (chainRows ++ [chainSecondSnap, chainSecondChild]) = .fork := by
  decide

theorem delta_with_child_is_fork :
    syncState (chainRows ++ [chainDelta, chainDeltaChild]) = .fork := by
  decide

theorem childless_snapshot_is_not_fork :
    syncState (chainRows ++ [chainLooseSnap]) = .token chainToken := by
  decide

theorem childless_delta_is_not_fork :
    syncState (chainRows ++ [chainLooseDelta]) = .token chainToken := by
  decide

end Peekbox
