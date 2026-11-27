/- `isWrite` is `peekbox_imap::reject::is_write`.
   The input is the command text as characters. -/

namespace Peekbox

def isSpace (c : Char) : Bool := decide (c = ' ')

def notSpace (c : Char) : Bool := decide (c ≠ ' ')

def tokensGo : Nat → List Char → List (List Char)
  | 0, _ => []
  | fuel + 1, cs =>
    let trimmed := cs.dropWhile isSpace
    if trimmed = [] then
      []
    else
      trimmed.takeWhile notSpace :: tokensGo fuel (trimmed.dropWhile notSpace)

def tokens (cs : List Char) : List (List Char) :=
  tokensGo cs.length cs

def foldText (cs : List Char) : List Char :=
  cs.map Char.toLower

def uidAtom : List Char := ['u', 'i', 'd']

def writeAtoms : List (List Char) :=
  [ ['a', 'p', 'p', 'e', 'n', 'd']
  , ['s', 't', 'o', 'r', 'e']
  , ['c', 'o', 'p', 'y']
  , ['m', 'o', 'v', 'e']
  , ['e', 'x', 'p', 'u', 'n', 'g', 'e']
  , ['c', 'r', 'e', 'a', 't', 'e']
  , ['d', 'e', 'l', 'e', 't', 'e']
  , ['r', 'e', 'n', 'a', 'm', 'e']
  , ['s', 'u', 'b', 's', 'c', 'r', 'i', 'b', 'e']
  , ['u', 'n', 's', 'u', 'b', 's', 'c', 'r', 'i', 'b', 'e']
  , ['r', 'e', 'p', 'l', 'a', 'c', 'e'] ]

def isWrite (command : List Char) : Bool :=
  match (tokens command).map foldText with
  | [] => false
  | a :: rest =>
    if a == uidAtom then
      match rest with
      | b :: _ => writeAtoms.contains b
      | [] => false
    else
      writeAtoms.contains a

theorem dropWhile_no_space (cs : List Char) (h : ∀ c ∈ cs, c ≠ ' ') :
    cs.dropWhile isSpace = cs := by
  cases cs with
  | nil => simp
  | cons c cs =>
    have hc : ¬ isSpace c := by simp [isSpace, h c (by simp)]
    exact List.dropWhile_cons_of_neg hc

theorem takeWhile_no_space (cs : List Char) (h : ∀ c ∈ cs, c ≠ ' ') :
    cs.takeWhile notSpace = cs := by
  induction cs with
  | nil => simp
  | cons c cs ih =>
    have hc : notSpace c = true := by simp [notSpace, h c (by simp)]
    rw [List.takeWhile_cons_of_pos hc]
    exact congrArg (List.cons c) (ih fun c' hc' => h c' (by simp [hc']))

theorem dropWhile_not_space_nil (cs : List Char) (h : ∀ c ∈ cs, c ≠ ' ') :
    cs.dropWhile notSpace = [] := by
  induction cs with
  | nil => simp
  | cons c cs ih =>
    have hc : notSpace c = true := by simp [notSpace, h c (by simp)]
    rw [List.dropWhile_cons_of_pos hc]
    exact ih fun c' hc' => h c' (by simp [hc'])

theorem tokensGo_empty (n : Nat) : tokensGo n [] = [] := by
  cases n <;> simp [tokensGo]

theorem tokens_atom (cs : List Char) (hne : cs ≠ []) (h : ∀ c ∈ cs, c ≠ ' ') :
    tokens cs = [cs] := by
  unfold tokens
  cases cs with
  | nil => exact (hne rfl).elim
  | cons c cs =>
    simp only [List.length_cons, tokensGo]
    have hc : ¬ isSpace c := by simp [isSpace, h c (by simp)]
    rw [List.dropWhile_cons_of_neg hc]
    rw [ite_eq_right (by simp : (c :: cs) ≠ [])]
    rw [takeWhile_no_space (c :: cs) h, dropWhile_not_space_nil (c :: cs) h]
    simp [tokensGo_empty]

theorem takeWhile_append_space (a b : List Char) (h : ∀ c ∈ a, c ≠ ' ') :
    (a ++ ' ' :: b).takeWhile notSpace = a := by
  induction a with
  | nil =>
    simp [notSpace]
  | cons c acs ih =>
    have hc : notSpace c = true := by simp [notSpace, h c (by simp)]
    rw [List.cons_append, List.takeWhile_cons_of_pos hc]
    exact congrArg (List.cons c) (ih fun c' hc' => h c' (by simp [hc']))

theorem dropWhile_append_space (a b : List Char) (h : ∀ c ∈ a, c ≠ ' ') :
    (a ++ ' ' :: b).dropWhile notSpace = ' ' :: b := by
  induction a with
  | nil => simp [notSpace]
  | cons c acs ih =>
    have hc : notSpace c = true := by simp [notSpace, h c (by simp)]
    rw [List.cons_append, List.dropWhile_cons_of_pos hc]
    exact ih fun c' hc' => h c' (by simp [hc'])

theorem dropWhile_one_space (b : List Char) (h : ∀ c ∈ b, c ≠ ' ') :
    (' ' :: b).dropWhile isSpace = b := by
  have hc : isSpace ' ' = true := by simp [isSpace]
  rw [List.dropWhile_cons_of_pos hc, dropWhile_no_space b h]

theorem tokens_two (a b : List Char) (ha : a ≠ []) (hb : b ≠ [])
    (hsa : ∀ c ∈ a, c ≠ ' ') (hsb : ∀ c ∈ b, c ≠ ' ') :
    tokens (a ++ [' '] ++ b) = [a, b] := by
  have happ : a ++ [' '] ++ b = a ++ (' ' :: b) := by simp
  rw [happ]
  unfold tokens
  cases a with
  | nil => exact (ha rfl).elim
  | cons c acs =>
    cases b with
    | nil => exact (hb rfl).elim
    | cons d ds =>
      have hsa' : ∀ c' ∈ c :: acs, c' ≠ ' ' := by simpa using hsa
      have hsb' : ∀ c' ∈ d :: ds, c' ≠ ' ' := by simpa using hsb
      have hlen : ((c :: acs) ++ (' ' :: d :: ds)).length =
          (acs.length + ds.length + 2) + 1 := by
        simp
        omega
      rw [hlen]
      unfold tokensGo
      have hc : ¬ isSpace c := by simp [isSpace, hsa c (by simp)]
      have htrim : ((c :: acs) ++ (' ' :: d :: ds)).dropWhile isSpace =
          (c :: acs) ++ (' ' :: d :: ds) := by
        simpa [List.cons_append] using
          List.dropWhile_cons_of_neg (p := isSpace) (a := c)
            (l := acs ++ (' ' :: d :: ds)) hc
      rw [htrim]
      rw [ite_eq_right (by simp : ((c :: acs) ++ (' ' :: d :: ds)) ≠ [])]
      rw [takeWhile_append_space (c :: acs) (d :: ds) hsa']
      rw [dropWhile_append_space (c :: acs) (d :: ds) hsa']
      have hfuel : acs.length + ds.length + 2 = (acs.length + ds.length + 1) + 1 := by omega
      rw [hfuel]
      unfold tokensGo
      rw [dropWhile_one_space (d :: ds) hsb']
      rw [ite_eq_right (by simp : (d :: ds) ≠ [])]
      rw [takeWhile_no_space (d :: ds) hsb', dropWhile_not_space_nil (d :: ds) hsb']
      simp [tokensGo_empty]

theorem fold_not_uid (cs : List Char) (h : foldText cs ∈ writeAtoms) :
    foldText cs ≠ uidAtom := by
  intro heq
  simp [heq, writeAtoms, uidAtom] at h

theorem isWrite_of_atom (cs : List Char) (hne : cs ≠ []) (hsp : ∀ c ∈ cs, c ≠ ' ')
    (hmem : foldText cs ∈ writeAtoms) : isWrite cs = true := by
  have ht := tokens_atom cs hne hsp
  have huid := fold_not_uid cs hmem
  have hbeq : (foldText cs == uidAtom) = false := by
    simpa [beq_eq_false_iff_ne] using huid
  simp [isWrite, ht, hbeq, hmem]

theorem fold_uid : foldText ['U', 'I', 'D'] = uidAtom := by
  decide

theorem isWrite_uid (cs : List Char) (hne : cs ≠ []) (hsp : ∀ c ∈ cs, c ≠ ' ')
    (hmem : foldText cs ∈ writeAtoms) :
    isWrite (['U', 'I', 'D', ' '] ++ cs) = true := by
  have ht := tokens_two ['U', 'I', 'D'] cs (by decide) hne (by decide) hsp
  have hcmd : ['U', 'I', 'D', ' '] ++ cs = ['U', 'I', 'D'] ++ [' '] ++ cs := by simp
  simp [isWrite, hcmd, ht, fold_uid, hmem]

theorem isWrite_other (cs : List Char) (hne : cs ≠ []) (hsp : ∀ c ∈ cs, c ≠ ' ')
    (hmem : foldText cs ∉ writeAtoms) (huid : foldText cs ≠ uidAtom) :
    isWrite cs = false := by
  have ht := tokens_atom cs hne hsp
  have hbeq : (foldText cs == uidAtom) = false := by
    simpa [beq_eq_false_iff_ne] using huid
  simp [isWrite, ht, hbeq, hmem]

theorem isWrite_uid_other (cs : List Char) (hne : cs ≠ []) (hsp : ∀ c ∈ cs, c ≠ ' ')
    (hmem : foldText cs ∉ writeAtoms) :
    isWrite (['U', 'I', 'D', ' '] ++ cs) = false := by
  have ht := tokens_two ['U', 'I', 'D'] cs (by decide) hne (by decide) hsp
  have hcmd : ['U', 'I', 'D', ' '] ++ cs = ['U', 'I', 'D'] ++ [' '] ++ cs := by simp
  simp [isWrite, hcmd, ht, fold_uid, hmem]

theorem every_write_atom : writeAtoms.all (fun a => isWrite a) = true := by
  decide

theorem every_uid_write :
    writeAtoms.all (fun a => isWrite (['U', 'I', 'D', ' '] ++ a)) = true := by
  decide

theorem isWrite_trim_append :
    isWrite (' ' :: ['A', 'P', 'P', 'E', 'N', 'D'] ++ [' ']) = true := by
  decide

theorem reject_vector :
    isWrite ['A', 'P', 'P', 'E', 'N', 'D'] = true ∧
    isWrite ['s', 't', 'o', 'r', 'e'] = true ∧
    isWrite ['U', 'I', 'D', ' ', 'S', 'T', 'O', 'R', 'E'] = true ∧
    isWrite ['U', 'I', 'D', ' ', 'E', 'X', 'P', 'U', 'N', 'G', 'E'] = true ∧
    isWrite ['M', 'o', 'v', 'e'] = true ∧
    isWrite ['F', 'E', 'T', 'C', 'H'] = false ∧
    isWrite ['U', 'I', 'D', ' ', 'F', 'E', 'T', 'C', 'H'] = false ∧
    isWrite ['U', 'I', 'D', ' ', 'S', 'E', 'A', 'R', 'C', 'H'] = false ∧
    isWrite ['S', 'E', 'L', 'E', 'C', 'T'] = false ∧
    isWrite ['E', 'X', 'A', 'M', 'I', 'N', 'E'] = false ∧
    isWrite ['N', 'O', 'O', 'P'] = false := by
  decide

end Peekbox
