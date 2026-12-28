/-
  Machine-checked proofs for the numbers of the duplicate detection
  (`contracts/duplicate-functions-v1.yaml`, GH-2779).

  A function is seen as a set of runs of five symbols. `a` and `b` are the
  sizes of two such sets, `s` is the number of runs in both. The code works with
  the fractions `s / (a + b - s)` and `2 s / (a + b)`; here they are compared by
  cross-multiplication, over natural numbers. Lean 4 core, zero proof holes.
-/

namespace Theorems.Quality.DuplicateFunctions

/-- The code computes `2 j / (1 + j)` from `j = s / u`, where `u = a + b - s` is
    the number of all runs. That is `2 s / (u + s)`, and `u + s` is `a + b`: the
    shared runs by the average size of the two sets. -/
theorem Similarity_Is_Share_Of_Average (a b s : Nat) (ha : s ≤ a) :
    2 * s * (a + b) = 2 * s * ((a + b - s) + s) := by
  rw [Nat.sub_add_cancel (Nat.le_trans ha (Nat.le_add_right a b))]

/-- The similarity is at most 1. -/
theorem Similarity_Bounded (a b s : Nat) (ha : s ≤ a) (hb : s ≤ b) :
    2 * s ≤ a + b := by
  omega

/-- It is 1 exactly if both functions have the same runs. -/
theorem Similarity_One_Iff_Same (a b s : Nat) (ha : s ≤ a) (hb : s ≤ b) :
    2 * s = a + b ↔ s = a ∧ s = b := by
  omega

/-- The order of the two functions makes no difference. -/
theorem Similarity_Symmetric (a b s : Nat) :
    2 * s * (b + a) = 2 * s * (a + b) := by
  rw [Nat.add_comm b a]

/-- The sizes alone rule a pair out only if it cannot reach the threshold
    `t / d`: no pair that reaches it is lost. -/
theorem Size_Filter_Loses_Nothing (a b s t d : Nat) (ha : s ≤ a) (hb : s ≤ b)
    (reaches : t * (a + b) ≤ d * (2 * s)) :
    t * (a + b) ≤ d * (2 * min a b) :=
  Nat.le_trans reaches (Nat.mul_le_mul_left d (Nat.mul_le_mul_left 2 (Nat.le_min.mpr ⟨ha, hb⟩)))

/-- The lines of all functions of a group. -/
def total : List Nat → Nat
  | [] => 0
  | n :: rest => n + total rest

/-- The lines of the longest one. -/
def longest : List Nat → Nat
  | [] => 0
  | n :: rest => max n (longest rest)

/-- What goes if only the longest function of a group stays. -/
def spare (group : List Nat) : Nat := total group - longest group

theorem longest_le_total (group : List Nat) : longest group ≤ total group := by
  induction group with
  | nil => exact Nat.le_refl 0
  | cons n rest ih =>
    simp only [longest, total]
    omega

/-- The subtraction never goes below zero, and what stays is one whole function. -/
theorem Spare_Lines_Keep_The_Longest (group : List Nat) :
    spare group + longest group = total group :=
  Nat.sub_add_cancel (longest_le_total group)

/-- A function without a copy has nothing to spare. -/
theorem Spare_Lines_Of_One (n : Nat) : spare [n] = 0 := by
  simp [spare, total, longest]

end Theorems.Quality.DuplicateFunctions
