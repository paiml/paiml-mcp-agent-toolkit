/-
  Machine-checked proofs for the decision kernels of CB-1227 (Same-Lock
  Self-Deadlock) and CB-1228 (AST Float Division-by-Zero)
  (`contracts/deadlock-divzero-safety-v1.yaml`).

  Scope note: these theorems verify the finite-state lock-conflict lattice,
  guard-release transition, and denominator-guard lattice of the decision
  kernels. Rust AST extraction fidelity is verified separately by planted
  red/green falsification tests.
-/

namespace Theorems.Comply.DeadlockDivZero

/-- Blocking lock acquisition kind on a single `self.<field>`. -/
inductive LockKind where
  | read
  | write
  | mutex
  deriving DecidableEq

/-- Same-field lock conflict decision kernel matching `same_lock_conflicts`. -/
def sameLockConflicts : LockKind → LockKind → Bool
  | .write, .read => true
  | .write, .write => true
  | .mutex, .mutex => true
  | .read, .write => true
  | _, _ => false

/-- Guard state for a single field before a callee invocation. -/
inductive GuardState where
  | released
  | held (k : LockKind)
  deriving DecidableEq

/-- Release transition (`drop(g)` or nested block exit). -/
def releaseGuard (_ : GuardState) : GuardState := .released

/-- Whether a field in `GuardState` conflicts with a callee acquiring `callee`. -/
def stateConflicts (s : GuardState) (callee : LockKind) : Bool :=
  match s with
  | .released => false
  | .held k => sameLockConflicts k callee

/-- Denominator zero-guard classification for `CB-1228`. -/
inductive DivGuard where
  | none
  | maxOne
  | positiveCheck
  | nonZeroCheck
  | earlyReturnZero
  | loopInvariant
  deriving DecidableEq

/-- Decision kernel: whether a denominator guard guarantees non-zero. -/
def isDenomGuarded : DivGuard → Bool
  | .none => false
  | .maxOne | .positiveCheck | .nonZeroCheck | .earlyReturnZero | .loopInvariant => true

/-- Theorem 1: All three fatal same-lock conflict classes return `true`,
    and `Read + Read` does not trigger the single-lock write/mutex conflict rule. -/
theorem SameLock_Conflict_Table :
    sameLockConflicts .write .read = true ∧
    sameLockConflicts .write .write = true ∧
    sameLockConflicts .mutex .mutex = true ∧
    sameLockConflicts .read .write = true ∧
    sameLockConflicts .read .read = false := by
  decide

/-- Theorem 2: Releasing a guard (`drop(g)` or block scope exit) clears any conflict
    for every possible callee lock kind. -/
theorem LockScope_Drop_Clears (s : GuardState) (callee : LockKind) :
    stateConflicts (releaseGuard s) callee = false := by
  rfl

/-- Theorem 3: `DivGuard` lattice soundness — `none` is never guarded, and every
    recognized non-zero guard variant is guarded. -/
theorem DivGuard_Lattice_Sound (g : DivGuard) :
    isDenomGuarded g = true ↔ g ≠ .none := by
  cases g <;> decide

/-- Theorem 4: Clamping any natural number with `max n 1` is strictly positive (`>= 1`). -/
theorem DivGuard_MaxOne_Positive (n : Nat) : 1 ≤ max n 1 :=
  Nat.le_max_right n 1

end Theorems.Comply.DeadlockDivZero
