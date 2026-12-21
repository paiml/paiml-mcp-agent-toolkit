/-
  Theorems.Comply.Ratchet — L5 universal proofs for CB-2102 monotonic ratchet
  order properties and anti-vacuity enforcement.
-/

namespace Theorems.Comply.Ratchet

/-- Lower-is-better ratchet check (e.g., violations, binary size, dep count). -/
def ratchetOk (measured baseline : Nat) : Bool :=
  decide (measured ≤ baseline)

/-- Anti-vacuity compliance gate: requires at least 1 measurement and 0 failures. -/
def gateOk (measuredCount failedCount : Nat) : Bool :=
  decide (measuredCount > 0 ∧ failedCount = 0)

/-- **Ratchet_Reflexive**: matching the baseline always passes. -/
theorem Ratchet_Reflexive : ∀ b : Nat, ratchetOk b b = true := by
  intro b
  simp [ratchetOk]

/-- **Ratchet_Transitive**: chained improvements never regress against the
    original baseline. -/
theorem Ratchet_Transitive :
    ∀ a b c : Nat,
      ratchetOk a b = true → ratchetOk b c = true → ratchetOk a c = true := by
  intro a b c hab hbc
  simp only [ratchetOk, decide_eq_true_eq] at *
  omega

/-- **Ratchet_Antisymmetric**: mutual ratchet satisfaction implies equality. -/
theorem Ratchet_Antisymmetric :
    ∀ a b : Nat,
      ratchetOk a b = true → ratchetOk b a = true → a = b := by
  intro a b hab hba
  simp only [ratchetOk, decide_eq_true_eq] at *
  omega

/-- **AntiVacuity_Zero_Fails**: measuring 0 items always fails the gate
    (prevents vacuous green). -/
theorem AntiVacuity_Zero_Fails :
    ∀ failed : Nat, gateOk 0 failed = false := by
  intro failed
  simp [gateOk]

/-- **Gate_Any_Failure_Fails**: any non-zero failure count always fails. -/
theorem Gate_Any_Failure_Fails :
    ∀ measured failed : Nat, failed > 0 → gateOk measured failed = false := by
  intro measured failed hf
  simp only [gateOk, decide_eq_false_iff_not]
  omega

end Theorems.Comply.Ratchet
