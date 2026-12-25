/-
  Machine-checked proofs for the counts pmat reports from lines and files
  (`contracts/counting-v1.yaml`).
-/
namespace Theorems.Quality.Counting

/-- The lines a test accepts are never more than the lines there are. -/
theorem Matching_At_Most_All {α : Type} (accepts : α → Bool) (lines : List α) :
    (lines.filter accepts).length ≤ lines.length :=
  List.length_filter_le accepts lines

/-- The sum over the files of a project. -/
def total {α : Type} (count : α → Nat) : List α → Nat
  | [] => 0
  | file :: rest => count file + total count rest

/-- Two parts of a project counted apart give the count of the whole. -/
theorem Counts_Add_Up {α : Type} (count : α → Nat) (a b : List α) :
    total count (a ++ b) = total count a + total count b := by
  induction a with
  | nil => simp [total]
  | cons file rest ih => rw [List.cons_append, total, total, ih, Nat.add_assoc]

/-- Per line: what it adds to both measures, and what `&&` or `||` add to the cyclomatic one alone. -/
theorem Cognitive_At_Most_Cyclomatic {α : Type} (shared logic : α → Nat) (lines : List α) :
    1 + total shared lines ≤ 1 + total (fun line => shared line + logic line) lines := by
  induction lines with
  | nil => simp [total]
  | cons line rest ih => simp only [total]; omega

/-- The cyclomatic measure of a file: one path, and one more per decision. -/
def paths {α : Type} (decides : α → Bool) (nodes : List α) : Nat :=
  1 + (nodes.filter decides).length

theorem One_More_Than_Decisions {α : Type} (decides : α → Bool) (nodes : List α) :
    paths decides nodes = (nodes.filter decides).length + 1 ∧
      (nodes.filter decides).length ≤ nodes.length :=
  ⟨Nat.add_comm _ _, List.length_filter_le decides nodes⟩

end Theorems.Quality.Counting
