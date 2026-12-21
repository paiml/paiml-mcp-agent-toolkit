/-
  Machine-checked proofs for `pmat analyze comprehensive` and `pmat analyze tdg`
  utilities (`contracts/analysis-utilities-v1.yaml`, GH-2666, Wave 1 PR-4).

  Universal / inductive theorems over natural numbers, lists, and booleans;
  hermetic Lean 4 core with zero proof holes.
-/

namespace Theorems.Cli.AnalysisUtilities

/-- Clamped percentile index matching `index.min(len - 1)`. -/
def clampedIndex (idx len : Nat) : Nat :=
  min idx (len - 1)

/-- SATD severity domain. -/
inductive SatdSeverity where
  | high
  | medium
  | low
  deriving DecidableEq

/-- SATD token classification matching `determine_satd_severity`. -/
inductive SatdToken where
  | hack
  | xxx
  | fixme
  | refactor
  | todo
  | other
  deriving DecidableEq

def classifySatd : SatdToken → SatdSeverity
  | .hack | .xxx => .high
  | .fixme | .refactor => .medium
  | .todo | .other => .low

/-- Integer-scaled TDG filter (`score` and `thresh` scaled by 10; critical threshold = 25). -/
def shouldIncludeTdg (score thresh : Nat) (criticalOnly : Bool) : Bool :=
  (!criticalOnly || decide (score > 25)) && decide (score >= thresh)

/-- Theorem 1: For any non-empty slice (`len > 0`), `clampedIndex idx len < len`. -/
theorem Percentile_Index_InBounds (idx len : Nat) (h : 0 < len) :
    clampedIndex idx len < len := by
  unfold clampedIndex
  have hsub : len - 1 < len := Nat.sub_lt h (by decide)
  exact Nat.lt_of_le_of_lt (Nat.min_le_right idx (len - 1)) hsub

/-- Theorem 2: Every SATD token maps to a valid severity, and high tokens map to `.high`. -/
theorem SatdSeverity_Total (t : SatdToken) :
    (classifySatd t = .high ∨ classifySatd t = .medium ∨ classifySatd t = .low) ∧
    (t = .hack ∨ t = .xxx → classifySatd t = .high) := by
  cases t <;> decide

/-- Theorem 3: Critical-only TDG inclusion always implies non-critical inclusion. -/
theorem TdgFilter_CriticalMonotone (score thresh : Nat) :
    shouldIncludeTdg score thresh true = true →
    shouldIncludeTdg score thresh false = true := by
  unfold shouldIncludeTdg
  intro h
  simp only [Bool.not_true, Bool.false_or, Bool.and_eq_true, decide_eq_true_eq] at h
  simp only [Bool.not_false, Bool.true_or, Bool.true_and, decide_eq_true_eq]
  exact h.2

/-- Theorem 4: Truncating a list to `topFiles` elements yields length `<= topFiles`. -/
theorem TopFiles_Bounded {α : Type} (xs : List α) (topFiles : Nat) :
    (xs.take topFiles).length ≤ topFiles := by
  rw [List.length_take]
  exact Nat.min_le_left topFiles xs.length

end Theorems.Cli.AnalysisUtilities
