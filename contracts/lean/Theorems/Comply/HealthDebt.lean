/-
  Theorems.Comply.HealthDebt — L5 proofs for the numbers of the debt check of
  `pmat maintain health` (`contracts/health-debt-v1.yaml`).
-/

namespace Theorems.Comply.HealthDebt

inductive Status where
  | pass
  | warn
  | fail
deriving DecidableEq

/-- What the check says for `total` items, `severe` of them high or critical. -/
def status (total severe : Nat) : Status :=
  if total = 0 then .pass else if severe = 0 then .warn else .fail

/-- The files of the items, each once. -/
def files {F : Type} [DecidableEq F] : List F → List F
  | [] => []
  | f :: rest => if f ∈ files rest then files rest else f :: files rest

/-- **Severe_At_Most_Total**: the severe items are some of the items. -/
theorem Severe_At_Most_Total {I : Type} (items : List I) (severe : I → Bool) :
    (items.filter severe).length ≤ items.length :=
  List.length_filter_le severe items

/-- **Files_At_Most_Total**: there are never more files with debt than items. -/
theorem Files_At_Most_Total {F : Type} [DecidableEq F] (items : List F) :
    (files items).length ≤ items.length := by
  induction items with
  | nil => simp [files]
  | cons f rest ih =>
    simp only [files]
    split
    · simp only [List.length_cons]; omega
    · simp only [List.length_cons]; omega

/-- **Pass_Iff_No_Debt**: the check passes exactly when there is no item. -/
theorem Pass_Iff_No_Debt (total severe : Nat) :
    status total severe = .pass ↔ total = 0 := by
  unfold status
  split
  · simp_all
  · split <;> simp_all

/-- **Fail_Iff_Severe**: it fails exactly when an item is severe. -/
theorem Fail_Iff_Severe (total severe : Nat) (h : severe ≤ total) :
    status total severe = .fail ↔ severe > 0 := by
  unfold status
  split
  · constructor
    · intro x; cases x
    · intro x; omega
  · split
    · constructor
      · intro x; cases x
      · intro x; omega
    · constructor
      · intro _; omega
      · intro _; rfl

end Theorems.Comply.HealthDebt
