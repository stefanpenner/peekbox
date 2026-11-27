/- `merge` is `peekbox_store::merge::merge`. -/

namespace Peekbox

structure Entry where
  uid : Nat
  blob : List Char
  flags : List (List Char)
  internaldate : List Char
  size : Nat
  jmapId : List Char
deriving DecidableEq, Repr

structure Manifest where
  uidvalidity : Nat
  uidnext : Nat
  entries : List Entry
deriving DecidableEq, Repr

structure Incoming where
  jmapId : List Char
  blob : List Char
  flags : List (List Char)
  internaldate : List Char
  size : Nat
deriving DecidableEq, Repr

inductive MergeError where
  | badFlag
  | badInternaldate
  | emptyJmapId
  | badBlob
deriving DecidableEq, Repr

def isDigit (c : Char) : Bool :=
  decide ('0' ≤ c ∧ c ≤ '9')

def isLetter (c : Char) : Bool :=
  decide (('A' ≤ c ∧ c ≤ 'Z') ∨ ('a' ≤ c ∧ c ≤ 'z'))

def isAlphaNum (c : Char) : Bool :=
  isLetter c || isDigit c

def isKeywordChar (c : Char) : Bool :=
  isAlphaNum c || decide (c = '$' ∨ c = '_' ∨ c = '.' ∨ c = '-')

def isLowerHex (c : Char) : Bool :=
  isDigit c || decide ('a' ≤ c ∧ c ≤ 'f')

def recentFlag : List Char := ['\\', 'R', 'e', 'c', 'e', 'n', 't']

def validBlob (s : List Char) : Bool :=
  decide (s.length = 64) && s.all isLowerHex

def validDate (s : List Char) : Bool :=
  match s with
  | [a, b, c, d, '-', e, f, '-', g, h, 'T', i, j, ':', k, l, ':', m, n, 'Z'] =>
    isDigit a && isDigit b && isDigit c && isDigit d &&
    isDigit e && isDigit f && isDigit g && isDigit h &&
    isDigit i && isDigit j && isDigit k && isDigit l &&
    isDigit m && isDigit n
  | _ => false

def validFlag (s : List Char) : Bool :=
  decide (s ≠ recentFlag) &&
    match s with
    | '\\' :: c :: rest =>
      isLetter c && decide (rest.length ≤ 30) && rest.all isAlphaNum
    | c :: rest =>
      (isAlphaNum c || decide (c = '$')) && decide (rest.length ≤ 30) &&
        rest.all isKeywordChar
    | [] => false

def check (inc : Incoming) : Except MergeError Unit :=
  if inc.jmapId == [] then
    .error .emptyJmapId
  else if validBlob inc.blob == false then
    .error .badBlob
  else if validDate inc.internaldate == false then
    .error .badInternaldate
  else if inc.flags.all validFlag == false then
    .error .badFlag
  else
    .ok ()

def applyOne (m : Manifest) (inc : Incoming) : Manifest :=
  if m.entries.any (fun e => e.jmapId == inc.jmapId) then
    { m with entries := m.entries.map fun e =>
        if e.jmapId == inc.jmapId then
          { e with flags := inc.flags, internaldate := inc.internaldate }
        else
          e }
  else
    { m with
      uidnext := m.uidnext + 1
      entries := m.entries ++ [{
        uid := m.uidnext
        blob := inc.blob
        flags := inc.flags
        internaldate := inc.internaldate
        size := inc.size
        jmapId := inc.jmapId }] }

def merge (prev : Manifest) : List Incoming → Except MergeError Manifest
  | [] => .ok prev
  | inc :: rest =>
    match check inc with
    | .error err => .error err
    | .ok () => merge (applyOne prev inc) rest

theorem applyOne_uidvalidity (m : Manifest) (inc : Incoming) :
    (applyOne m inc).uidvalidity = m.uidvalidity := by
  unfold applyOne
  split <;> rfl

theorem applyOne_uidnext (m : Manifest) (inc : Incoming) :
    m.uidnext ≤ (applyOne m inc).uidnext := by
  unfold applyOne
  split <;> simp <;> omega

theorem applyOne_length (m : Manifest) (inc : Incoming) :
    m.entries.length ≤ (applyOne m inc).entries.length := by
  unfold applyOne
  split <;> simp <;> omega

theorem applyOne_keeps (m : Manifest) (inc : Incoming) (e : Entry) (h : e ∈ m.entries) :
    ∃ e' ∈ (applyOne m inc).entries,
      e'.jmapId = e.jmapId ∧ e'.uid = e.uid ∧ e'.blob = e.blob ∧ e'.size = e.size := by
  unfold applyOne
  split
  · refine ⟨if e.jmapId == inc.jmapId then
      { e with flags := inc.flags, internaldate := inc.internaldate } else e, ?_, ?_⟩
    · rw [List.mem_map]
      exact ⟨e, h, by split <;> rfl⟩
    · split <;> simp
  · exact ⟨e, by simp [h], by simp⟩

theorem merge_monotonic (prev : Manifest) (incoming : List Incoming) (m : Manifest)
    (h : merge prev incoming = .ok m) :
    m.uidvalidity = prev.uidvalidity ∧
    prev.uidnext ≤ m.uidnext ∧
    prev.entries.length ≤ m.entries.length ∧
    ∀ e ∈ prev.entries, ∃ e' ∈ m.entries,
      e'.jmapId = e.jmapId ∧ e'.uid = e.uid ∧ e'.blob = e.blob ∧ e'.size = e.size := by
  induction incoming generalizing prev with
  | nil =>
    simp [merge] at h
    subst m
    refine ⟨rfl, Nat.le_refl _, Nat.le_refl _, ?_⟩
    intro e he
    exact ⟨e, he, rfl, rfl, rfl, rfl⟩
  | cons inc rest ih =>
    cases hcheck : check inc with
    | error err =>
      simp [merge, hcheck] at h
    | ok _ =>
      have h' : merge (applyOne prev inc) rest = .ok m := by
        simpa [merge, hcheck] using h
      have hstep := ih (applyOne prev inc) h'
      refine ⟨?_, ?_, ?_, ?_⟩
      · rw [hstep.1, applyOne_uidvalidity]
      · exact Nat.le_trans (applyOne_uidnext prev inc) hstep.2.1
      · exact Nat.le_trans (applyOne_length prev inc) hstep.2.2.1
      · intro e he
        obtain ⟨e1, he1, hid, huid, hblob, hsize⟩ := applyOne_keeps prev inc e he
        obtain ⟨e2, he2, hid2, huid2, hblob2, hsize2⟩ := hstep.2.2.2 e1 he1
        exact ⟨e2, he2, hid2.trans hid, huid2.trans huid, hblob2.trans hblob,
          hsize2.trans hsize⟩

theorem applyOne_flags (m : Manifest) (inc : Incoming) (e : Entry)
    (he : e ∈ m.entries) (hid : e.jmapId = inc.jmapId) :
    ∃ e' ∈ (applyOne m inc).entries,
      e'.jmapId = e.jmapId ∧ e'.flags = inc.flags ∧ e'.internaldate = inc.internaldate ∧
      e'.uid = e.uid ∧ e'.blob = e.blob ∧ e'.size = e.size := by
  have hany : (m.entries.any fun e => e.jmapId == inc.jmapId) = true := by
    rw [List.any_eq_true]
    exact ⟨e, he, by simp [hid]⟩
  unfold applyOne
  split
  · refine ⟨{ e with flags := inc.flags, internaldate := inc.internaldate }, ?_, by simp [hid]⟩
    rw [List.mem_map]
    exact ⟨e, he, by simp [hid]⟩
  · rename_i hneg
    simp [hany] at hneg

theorem applyOne_new (m : Manifest) (inc : Incoming)
    (h : ∀ e ∈ m.entries, e.jmapId ≠ inc.jmapId) :
    (applyOne m inc).uidnext = m.uidnext + 1 ∧
      { uid := m.uidnext
        blob := inc.blob
        flags := inc.flags
        internaldate := inc.internaldate
        size := inc.size
        jmapId := inc.jmapId } ∈ (applyOne m inc).entries := by
  have hany : (m.entries.any fun e => e.jmapId == inc.jmapId) = false := by
    rw [List.any_eq_false]
    intro e he
    simpa [beq_eq_false_iff_ne] using h e he
  simp [applyOne, hany]

theorem merge_new (prev : Manifest) (inc : Incoming) (m : Manifest)
    (hcheck : check inc = .ok ())
    (hnew : ∀ e ∈ prev.entries, e.jmapId ≠ inc.jmapId)
    (h : merge prev [inc] = .ok m) :
    m.uidnext = prev.uidnext + 1 ∧
      { uid := prev.uidnext
        blob := inc.blob
        flags := inc.flags
        internaldate := inc.internaldate
        size := inc.size
        jmapId := inc.jmapId } ∈ m.entries := by
  have hm : applyOne prev inc = m := by
    simpa [merge, hcheck] using h
  cases hm
  exact applyOne_new prev inc hnew

theorem merge_rejects_empty (prev : Manifest) (inc : Incoming) (h : inc.jmapId = []) :
    merge prev [inc] = .error .emptyJmapId := by
  simp [merge, check, h]

theorem merge_rejects_bad_blob (prev : Manifest) (inc : Incoming)
    (hid : inc.jmapId ≠ []) (hb : validBlob inc.blob = false) :
    merge prev [inc] = .error .badBlob := by
  simp [merge, check, hid, hb]

theorem merge_rejects_bad_date (prev : Manifest) (inc : Incoming)
    (hid : inc.jmapId ≠ []) (hb : validBlob inc.blob = true)
    (hd : validDate inc.internaldate = false) :
    merge prev [inc] = .error .badInternaldate := by
  simp [merge, check, hid, hb, hd]

theorem merge_rejects_bad_flag (prev : Manifest) (inc : Incoming)
    (hid : inc.jmapId ≠ []) (hb : validBlob inc.blob = true)
    (hd : validDate inc.internaldate = true)
    (hf : inc.flags.all validFlag = false) :
    merge prev [inc] = .error .badFlag := by
  simp [merge, check, hid, hb, hd, hf]

theorem validFlag_recent : validFlag recentFlag = false := by
  decide

theorem merge_rejects_recent (prev : Manifest) (inc : Incoming)
    (hid : inc.jmapId ≠ []) (hb : validBlob inc.blob = true)
    (hd : validDate inc.internaldate = true)
    (hf : recentFlag ∈ inc.flags) :
    merge prev [inc] = .error .badFlag := by
  have hall : inc.flags.all validFlag = false := by
    rw [List.all_eq_false]
    exact ⟨recentFlag, hf, by simp [validFlag_recent]⟩
  simp [merge, check, hid, hb, hd, hall]

def blobH : List Char :=
  ['2', 'c', 'f', '2', '4', 'd', 'b', 'a', '5', 'f', 'b', '0', 'a', '3', '0', 'e', '2', '6', 'e', '8', '3', 'b', '2', 'a', 'c', '5', 'b', '9', 'e', '2', '9', 'e', '1', 'b', '1', '6', '1', 'e', '5', 'c', '1', 'f', 'a', '7', '4', '2', '5', 'e', '7', '3', '0', '4', '3', '3', '6', '2', '9', '3', '8', 'b', '9', '8', '2', '4']

def blobW : List Char :=
  ['4', '8', '6', 'e', 'a', '4', '6', '2', '2', '4', 'd', '1', 'b', 'b', '4', 'f', 'b', '6', '8', '0', 'f', '3', '4', 'f', '7', 'c', '9', 'a', 'd', '9', '6', 'a', '8', 'f', '2', '4', 'e', 'c', '8', '8', 'b', 'e', '7', '3', 'e', 'a', '8', 'e', '5', 'a', '6', 'c', '6', '5', '2', '6', '0', 'e', '9', 'c', 'b', '8', 'a', '7']

def date0 : List Char :=
  ['2', '0', '2', '6', '-', '1', '1', '-', '2', '7', 'T', '0', '0', ':', '0', '0', ':', '0', '0', 'Z']

def date1 : List Char :=
  ['2', '0', '2', '6', '-', '1', '1', '-', '2', '7', 'T', '0', '1', ':', '0', '0', ':', '0', '0', 'Z']

def date2 : List Char :=
  ['2', '0', '2', '6', '-', '1', '1', '-', '2', '7', 'T', '0', '2', ':', '0', '0', ':', '0', '0', 'Z']

def flagSeen : List Char := ['\\', 'S', 'e', 'e', 'n']

def flagFlagged : List Char := ['\\', 'F', 'l', 'a', 'g', 'g', 'e', 'd']

def mergePrev : Manifest :=
  { uidvalidity := 1
    uidnext := 2
    entries := [{
      uid := 1
      blob := blobH
      flags := [flagSeen]
      internaldate := date0
      size := 5
      jmapId := ['A'] }] }

def mergeIncoming : List Incoming :=
  [ { jmapId := ['A']
      blob := blobW
      flags := [flagFlagged]
      internaldate := date1
      size := 5 }
  , { jmapId := ['B']
      blob := blobW
      flags := []
      internaldate := date2
      size := 5 } ]

def mergeExpect : Manifest :=
  { uidvalidity := 1
    uidnext := 3
    entries :=
      [ { uid := 1
          blob := blobH
          flags := [flagFlagged]
          internaldate := date1
          size := 5
          jmapId := ['A'] }
      , { uid := 2
          blob := blobW
          flags := []
          internaldate := date2
          size := 5
          jmapId := ['B'] } ] }

theorem merge_vector : merge mergePrev mergeIncoming = .ok mergeExpect := by
  rfl

end Peekbox
