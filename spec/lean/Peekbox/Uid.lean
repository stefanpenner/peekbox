/- `synthUid` is `peekbox_store::uid::synth_uid`.
   FNV-1a 32-bit. Offset `2166136261`. Prime `16777619`.
   The high bit is then set. -/

namespace Peekbox

def fnvOffset : UInt32 := 2166136261

def fnvPrime : UInt32 := 16777619

def fnv1a (bytes : List UInt8) : UInt32 :=
  bytes.foldl (fun acc b => (acc ^^^ b.toUInt32) * fnvPrime) fnvOffset

def synthUid (jmapId : List UInt8) : UInt32 :=
  fnv1a jmapId ||| 0x80000000

theorem fnvOffset_value : fnvOffset = 2166136261 := rfl

theorem fnvPrime_value : fnvPrime = 16777619 := rfl

theorem fnv1a_nil : fnv1a [] = fnvOffset := by
  simp [fnv1a]

theorem fnv1a_cons (b : UInt8) (bs : List UInt8) :
    fnv1a (b :: bs) =
      bs.foldl (fun acc byte => (acc ^^^ byte.toUInt32) * fnvPrime)
        ((fnvOffset ^^^ b.toUInt32) * fnvPrime) := by
  simp [fnv1a]

theorem synthUid_eq_fnv (id : List UInt8) :
    synthUid id = fnv1a id ||| 0x80000000 := rfl

/-- The same bytes always give the same uid. -/
theorem synthUid_deterministic (a b : List UInt8) (h : a = b) :
    synthUid a = synthUid b := by
  subst h
  rfl

private theorem boolOrAnd (a b : Bool) : ((a || b) && b) = b := by
  cases a <;> cases b <;> rfl

private theorem bitvecOrAnd (x m : BitVec w) : (x ||| m) &&& m = m := by
  apply BitVec.eq_of_getLsbD_eq
  intro i _
  simp only [BitVec.getLsbD_and, BitVec.getLsbD_or]
  exact boolOrAnd _ _

theorem uint32OrAnd (x m : UInt32) : (x ||| m) &&& m = m := by
  cases x with
  | ofBitVec xv =>
    cases m with
    | ofBitVec mv =>
      apply congrArg UInt32.ofBitVec
      simpa [OrOp.or, AndOp.and, UInt32.lor, UInt32.land] using bitvecOrAnd xv mv

theorem synthUid_highBit (id : List UInt8) :
    synthUid id &&& 0x80000000 = 0x80000000 := by
  simpa [synthUid] using uint32OrAnd (fnv1a id) (0x80000000 : UInt32)

end Peekbox
