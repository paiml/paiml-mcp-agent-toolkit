-- Machine-checked hole-free proofs for enhanced reporting health scoring and risk levels.
-- Zero extra axioms.

namespace Theorems.Reporting.HealthScore

/-- Integer-scaled health score after capped deductions (max deductions: 20 + 15 + 15 + 20 = 70). -/
def healthScore (pComp pDead pDup pTdg : Nat) : Nat :=
  let d := min pComp 20 + min pDead 15 + min pDup 15 + min pTdg 20
  100 - d

/-- Theorem 1: Health score is universally bounded in [30, 100] and hence <= 100. -/
theorem HealthScore_Bounded_100 (pComp pDead pDup pTdg : Nat) :
    30 ≤ healthScore pComp pDead pDup pTdg ∧ healthScore pComp pDead pDup pTdg ≤ 100 := by
  dsimp only [healthScore]
  omega

/-- Theorem 2: Zero penalties always yield a perfect score of 100. -/
theorem HealthScore_ZeroPenalties_Perfect :
    healthScore 0 0 0 0 = 100 := by
  rfl

/-- Risk rank: 0 = Low, 1 = Medium, 2 = High, 3 = Critical. -/
def riskRank (score : Nat) : Nat :=
  if score ≥ 80 then 0
  else if score ≥ 60 then 1
  else if score ≥ 40 then 2
  else 3

/-- Theorem 3: Higher health score never increases risk rank (monotonicity). -/
theorem RiskLevel_Monotonic (s1 s2 : Nat) (h : s1 ≤ s2) :
    riskRank s2 ≤ riskRank s1 := by
  unfold riskRank
  repeat (first | split | omega)

/-- Theorem 4: Risk rank is always in [0, 3]. -/
theorem RiskLevel_Bounded (s : Nat) : riskRank s ≤ 3 := by
  unfold riskRank
  repeat (first | split | omega)

end Theorems.Reporting.HealthScore
