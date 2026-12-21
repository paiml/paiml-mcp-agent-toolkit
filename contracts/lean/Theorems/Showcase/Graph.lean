/-
  Theorems.Showcase.Graph — L5 universal/inductive proofs for 3D codebase graph
  metrics and filter monotonicity (`contracts/repo-showcase-v1.yaml`).

  Pure Lean 4 core — zero Mathlib, zero proof holes, zero extra assumptions.
-/

namespace Theorems.Showcase.Graph

/-- Total in-degree summed over all directed edges (each edge contributes 1). -/
def totalInDegree : List (Nat × Nat) → Nat
  | [] => 0
  | _ :: rest => 1 + totalInDegree rest

/-- Total out-degree summed over all directed edges (each edge contributes 1). -/
def totalOutDegree : List (Nat × Nat) → Nat
  | [] => 0
  | _ :: rest => 1 + totalOutDegree rest

/-- **Handshaking_In_Eq_Len**: sum of in-degrees equals the number of edges for
    every finite directed graph (proven by structural induction). -/
theorem Handshaking_In_Eq_Len :
    ∀ edges : List (Nat × Nat), totalInDegree edges = edges.length := by
  intro edges
  induction edges with
  | nil => rfl
  | cons _ rest ih =>
    simp [totalInDegree, ih]
    omega

/-- **Handshaking_Out_Eq_Len**: sum of out-degrees equals the number of edges. -/
theorem Handshaking_Out_Eq_Len :
    ∀ edges : List (Nat × Nat), totalOutDegree edges = edges.length := by
  intro edges
  induction edges with
  | nil => rfl
  | cons _ rest ih =>
    simp [totalOutDegree, ih]
    omega

/-- **Handshaking_In_Eq_Out**: total in-degree always equals total out-degree. -/
theorem Handshaking_In_Eq_Out :
    ∀ edges : List (Nat × Nat), totalInDegree edges = totalOutDegree edges := by
  intro edges
  rw [Handshaking_In_Eq_Len, Handshaking_Out_Eq_Len]

/-- **Filter_Monotone**: raising a minimum threshold (LOC, complexity, churn,
    SATD, or PageRank) never increases the number of visible nodes. -/
theorem Filter_Monotone :
    ∀ (t1 t2 : Nat) (xs : List Nat),
      t1 ≤ t2 →
      (xs.filter (fun x => decide (t2 ≤ x))).length ≤
      (xs.filter (fun x => decide (t1 ≤ x))).length := by
  intro t1 t2 xs h
  induction xs with
  | nil => simp
  | cons x rest ih =>
    simp only [List.filter]
    by_cases h2 : t2 ≤ x
    · have h1 : t1 ≤ x := Nat.le_trans h h2
      simp [h1, h2]
      omega
    · by_cases h1 : t1 ≤ x
      · simp [h1, h2]
        omega
      · simp [h1, h2]
        exact ih

/-- **Filter_Zero_Preserves_All**: a threshold of 0 keeps every node visible. -/
theorem Filter_Zero_Preserves_All :
    ∀ xs : List Nat,
      (xs.filter (fun x => decide (0 ≤ x))).length = xs.length := by
  intro xs
  induction xs with
  | nil => rfl
  | cons x rest ih =>
    simp [ih]

/-- **Total_Repo_Ge_Sampled**: `total_repo_files` is always `>= total_files`. -/
theorem Total_Repo_Ge_Sampled :
    ∀ total cap : Nat, min total cap ≤ total := by
  intro total cap
  omega

end Theorems.Showcase.Graph
