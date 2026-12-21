/-
  Machine-checked proofs for `pmat qa-work` validation & Popperian gateway
  invariants (`contracts/qa-validation-v1.yaml`, GH-2666, PR-3b).

  Universal / inductive theorems over natural numbers and booleans; hermetic
  Lean 4 core with zero proof holes.
-/

namespace Theorems.Comply.QaGate

/-- Integer-scaled percentage score `[0, 100]` with total-zero guard. -/
def overallScorePct (passed total : Nat) : Nat :=
  if total == 0 then 0 else (100 * passed) / total

/-- Pass decision matching `determine_pass` (scaled to integers). -/
def determinePass (score : Nat) (strict : Bool) : Bool :=
  (decide (score >= 80) && !strict) || decide (score >= 95)

/-- Popperian Falsifiability gateway predicate. -/
def gatewayPassed (score threshold proven : Nat) : Bool :=
  decide (score >= threshold) && decide (proven > 0)

/-- Claim validation outcomes for Popperian spec scoring. -/
inductive ClaimStatus where
  | proven
  | manualRequired
  | falsified
  | unfalsified
  | skipped
  deriving DecidableEq

/-- Credit pair `(provenCredit, manualCredit)` matching `claim_credit`. -/
def claimCredit : ClaimStatus → Nat × Nat
  | .proven => (1, 0)
  | .manualRequired => (0, 1)
  | .falsified => (0, 0)
  | .unfalsified => (0, 0)
  | .skipped => (0, 0)

/-- Theorem 1: Whenever `passed <= total`, `overallScorePct` is bounded in `[0, 100]`. -/
theorem OverallScore_Bounded_100 (passed total : Nat) (h : passed ≤ total) :
    overallScorePct passed total ≤ 100 := by
  unfold overallScorePct
  cases total with
  | zero => simp
  | succ k =>
    simp only [beq_iff_eq, Nat.succ_ne_zero, ↓reduceIte]
    exact Nat.div_le_of_le_mul (by rw [Nat.mul_comm]; exact Nat.mul_le_mul_right 100 h)

/-- Theorem 2: Strict pass (`>= 95`) always implies non-strict pass (`>= 80`). -/
theorem StrictPass_Implies_NonStrictPass (score : Nat) :
    determinePass score true = true → determinePass score false = true := by
  unfold determinePass
  intro h
  simp only [Bool.not_true, Bool.and_false, Bool.false_or, decide_eq_true_eq] at h
  simp only [Bool.not_false, Bool.and_true, Bool.or_eq_true, decide_eq_true_eq]
  exact Or.inl (Nat.le_trans (by decide : 80 ≤ 95) h)

/-- Theorem 3: Zero proven claims can never satisfy the Falsifiability gateway. -/
theorem Gateway_Requires_Proven (score threshold : Nat) :
    gatewayPassed score threshold 0 = false := by
  unfold gatewayPassed
  simp

/-- Theorem 4: Claim credit conservation — every status earns at most 1 total credit,
    and manual claims never earn proven credit. -/
theorem ClaimCredit_Conservation (s : ClaimStatus) :
    (claimCredit s).1 + (claimCredit s).2 ≤ 1 ∧
    ((claimCredit s).2 = 1 → (claimCredit s).1 = 0) := by
  cases s <;> decide

end Theorems.Comply.QaGate
