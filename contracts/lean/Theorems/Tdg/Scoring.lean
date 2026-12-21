/-
  Theorems.Tdg.Scoring — L5 universal proofs for TDG score clamping and
  additive penalty monotonicity (`contracts/tdg-grade-order-v1.yaml`).
-/

namespace Theorems.Tdg.Scoring

/-- Clamp an integer TDG score into `[0, 100]`. -/
def clamp100 (s : Nat) : Nat :=
  if s ≤ 100 then s else 100

/-- Apply a non-negative defect penalty to a base score and clamp to `[0, 100]`. -/
def applyPenalty (base penalty : Nat) : Nat :=
  clamp100 (base - penalty)

/-- **Score_Bounded_100**: clamped TDG scores never exceed 100. -/
theorem Score_Bounded_100 : ∀ s : Nat, clamp100 s ≤ 100 := by
  intro s
  unfold clamp100
  split <;> omega

/-- **Score_Clamp_Idempotent**: clamping twice equals clamping once. -/
theorem Score_Clamp_Idempotent : ∀ s : Nat, clamp100 (clamp100 s) = clamp100 s := by
  intro s
  unfold clamp100
  split <;> simp [*]

/-- **Score_Penalty_Monotone**: adding more defect penalties never increases
    the resulting TDG score. -/
theorem Score_Penalty_Monotone :
    ∀ base p1 p2 : Nat, p1 ≤ p2 → applyPenalty base p2 ≤ applyPenalty base p1 := by
  intro base p1 p2 hp
  unfold applyPenalty clamp100
  split <;> split <;> omega

/-- **Score_Zero_Penalty_Identity**: zero penalty leaves any valid base score
    unchanged. -/
theorem Score_Zero_Penalty_Identity :
    ∀ base : Nat, base ≤ 100 → applyPenalty base 0 = base := by
  intro base hb
  unfold applyPenalty clamp100
  simp [hb]

/-- **Score_ApplyPenalty_Bounded**: `applyPenalty` always returns `<= 100`. -/
theorem Score_ApplyPenalty_Bounded :
    ∀ base penalty : Nat, applyPenalty base penalty ≤ 100 := by
  intro base penalty
  exact Score_Bounded_100 (base - penalty)

end Theorems.Tdg.Scoring
