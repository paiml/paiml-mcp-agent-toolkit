/-
  Machine-checked proofs for TeamOnboarding scoring & TDG AlertManager
  invariants (`contracts/onboarding-alerts-v1.yaml`, GH-2666, Wave 1 PR-5).

  Universal / inductive theorems over natural numbers and states; hermetic
  Lean 4 core with zero proof holes.
-/

namespace Theorems.Quality.OnboardingAlerts

/-- Integer-scaled engagement score capped at 100. -/
def engagementScorePct (completed total exercises improvements : Nat) : Nat :=
  let ratio := if total == 0 then 0 else (100 * completed) / total
  let exBonus := min (exercises * 10) 30
  let impBonus := min (improvements * 5) 20
  min (ratio + exBonus + impBonus) 100

/-- Integer-scaled phase progress `[0, 100]` with zero-total guard. -/
def phaseProgressPct (completed total : Nat) : Nat :=
  if total == 0 then 0 else (100 * completed) / total

/-- Onboarding phase progression state machine. -/
inductive Phase where
  | introduction
  | monitoringSetup
  | metricsLearning
  | enforcementConfig
  | automationSetup
  | advancedFeatures
  | productionReady
  deriving DecidableEq

def nextPhase : Phase → Phase
  | .introduction => .monitoringSetup
  | .monitoringSetup => .metricsLearning
  | .metricsLearning => .enforcementConfig
  | .enforcementConfig => .automationSetup
  | .automationSetup => .advancedFeatures
  | .advancedFeatures => .productionReady
  | .productionReady => .productionReady

/-- Theorem 1: Engagement score is always bounded by 100. -/
theorem EngagementScore_Bounded_100 (c t e i : Nat) :
    engagementScorePct c t e i ≤ 100 := by
  unfold engagementScorePct
  exact Nat.min_le_right _ 100

/-- Theorem 2: Phase progress is always bounded by 100 when `completed <= total`. -/
theorem PhaseProgress_Bounded_100 (completed total : Nat) (h : completed ≤ total) :
    phaseProgressPct completed total ≤ 100 := by
  unfold phaseProgressPct
  cases total with
  | zero => simp
  | succ k =>
    simp only [beq_iff_eq, Nat.succ_ne_zero, ↓reduceIte]
    exact Nat.div_le_of_le_mul (by rw [Nat.mul_comm]; exact Nat.mul_le_mul_right 100 h)

/-- Theorem 3: Evicting front elements down to `maxSize` keeps length `<= maxSize`. -/
theorem AlertHistory_Bounded (len maxSize : Nat) :
    min len maxSize ≤ maxSize :=
  Nat.min_le_right len maxSize

/-- Theorem 4: Every onboarding phase reaches `.productionReady` within 6 transitions,
    and `.productionReady` is a fixed point. -/
theorem Phase_Reaches_Terminal (p : Phase) :
    nextPhase (nextPhase (nextPhase (nextPhase (nextPhase (nextPhase p))))) = .productionReady ∧
    nextPhase .productionReady = .productionReady := by
  cases p <;> decide

end Theorems.Quality.OnboardingAlerts
