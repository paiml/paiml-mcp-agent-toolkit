/-
  Theorems.Serve.PathSafety — L5 universal/inductive proofs for HTTP static
  path traversal rejection (`safe_resolve_static_path` in `showcase_serve`).
-/

namespace Theorems.Serve.PathSafety

/-- A single URL path segment is safe iff it is non-empty and not `".."` or `"."`. -/
def safeSegment (seg : String) : Bool :=
  seg != "" && seg != "." && seg != ".."

/-- A segmented relative path is safe iff every segment is safe. -/
def safeSegments : List String → Bool
  | [] => true
  | seg :: rest => safeSegment seg && safeSegments rest

/-- **PathSafety_Reject_Parent_Head**: any path starting with `".."` is rejected. -/
theorem PathSafety_Reject_Parent_Head :
    ∀ rest : List String, safeSegments (".." :: rest) = false := by
  intro rest
  simp [safeSegments, safeSegment]

/-- **PathSafety_Reject_Parent_Anywhere**: any path containing `".."` at any
    depth is universally rejected (proven by structural induction). -/
theorem PathSafety_Reject_Parent_Anywhere :
    ∀ segs : List String, ".." ∈ segs → safeSegments segs = false := by
  intro segs hmem
  induction segs with
  | nil => cases hmem
  | cons seg rest ih =>
    simp only [safeSegments]
    cases hmem with
    | head =>
      simp [safeSegment]
    | tail _ htail =>
      have hr := ih htail
      simp [hr]

/-- **PathSafety_Reject_Empty_Anywhere**: empty segments (e.g. `//`) are rejected. -/
theorem PathSafety_Reject_Empty_Anywhere :
    ∀ segs : List String, "" ∈ segs → safeSegments segs = false := by
  intro segs hmem
  induction segs with
  | nil => cases hmem
  | cons seg rest ih =>
    simp only [safeSegments]
    cases hmem with
    | head =>
      simp [safeSegment]
    | tail _ htail =>
      have hr := ih htail
      simp [hr]

/-- **PathSafety_Append**: concatenating two paths is safe iff both are safe. -/
theorem PathSafety_Append :
    ∀ a b : List String,
      safeSegments (a ++ b) = (safeSegments a && safeSegments b) := by
  intro a b
  induction a with
  | nil => simp [safeSegments]
  | cons seg rest ih =>
    simp [safeSegments, ih, Bool.and_assoc]

end Theorems.Serve.PathSafety
