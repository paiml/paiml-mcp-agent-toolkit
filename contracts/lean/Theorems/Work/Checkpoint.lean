-- Universal/inductive proofs for `pmat work` handlers (`checkpoint`, `annotate`, `score`).
-- Machine-checked hole-free proofs with zero extra axioms.

namespace Theorems.Work.Checkpoint

/-- Checkpoint conjunction over invariant pass flags. -/
def allPass (results : List Bool) : Bool :=
  results.all id

/-- Theorem 1: `allPass` holds iff every element in `results` is `true`. -/
theorem Checkpoint_AllPass_Conjunction (results : List Bool) :
    allPass results = true ↔ ∀ b ∈ results, b = true := by
  unfold allPass
  simp [List.all_eq_true]

/-- Theorem 2: Prepending a failed invariant (`false`) always fails the checkpoint. -/
theorem Checkpoint_SingleFailure_Fails (rest : List Bool) :
    allPass (false :: rest) = false := by
  rfl

/-- Count file-size violations over a list of line counts against `maxLines`. -/
def violationCount (counts : List Nat) (maxLines : Nat) : Nat :=
  (counts.filter (fun n => decide (n > maxLines))).length

/-- Theorem 3: Zero file-size violations iff every file is at most `maxLines`. -/
theorem FileSize_NoViolations_Iff_Bounded (counts : List Nat) (maxLines : Nat) :
    violationCount counts maxLines = 0 ↔ ∀ n ∈ counts, n ≤ maxLines := by
  induction counts with
  | nil =>
    simp [violationCount]
  | cons x xs ih =>
    unfold violationCount at ih ⊢
    by_cases h : x > maxLines
    · simp [h]
      omega
    · simp [h, ih]
      intro _
      omega

/-- Integer-scaled spec score (2x scale so 2.5 pts/criterion is exact Nat 5).
    Max raw = 200 (representing 100.0). -/
def specScore2x
    (hasIssue : Bool) (examples criteria claims : Nat)
    (hasTitle : Bool) (tests citations : Nat) : Nat :=
  let raw :=
    (if hasIssue then 20 else 0) +
    Nat.min examples 5 * 8 +
    Nat.min criteria 10 * 5 +
    Nat.min claims 15 * 2 +
    (if hasTitle then 10 else 0) +
    Nat.min tests 5 * 6 +
    Nat.min citations 5 * 4
  Nat.min raw 200

/-- Theorem 4: Spec score is universally bounded in [0, 100] (200 in 2x scale). -/
theorem SpecScore_Bounded_100
    (hasIssue : Bool) (examples criteria claims : Nat)
    (hasTitle : Bool) (tests citations : Nat) :
    specScore2x hasIssue examples criteria claims hasTitle tests citations ≤ 200 := by
  unfold specScore2x
  exact Nat.min_le_right _ 200

/-- Theorem 5: LCOV integer percentage is bounded by 100 whenever `hit ≤ found` and `found > 0`. -/
theorem Lcov_Pct_Bounded_100 (hit found : Nat) (hLe : hit ≤ found) (_hPos : found > 0) :
    (100 * hit) / found ≤ 100 := by
  apply Nat.div_le_of_le_mul
  have hmul : 100 * hit ≤ 100 * found := Nat.mul_le_mul_left 100 hLe
  omega

end Theorems.Work.Checkpoint
