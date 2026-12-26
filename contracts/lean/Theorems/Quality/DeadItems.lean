/-
  Theorems.Quality.DeadItems — L5 proofs for the number of unused items that
  `pmat analyze dead-code` reads from the compiler (`contracts/dead-items-v1.yaml`).
-/

namespace Theorems.Quality.DeadItems

/-- A span of a compiler message. -/
structure Span where
  primary : Bool
  marked : String

/-- The spans that stand for an item. -/
def primaries (spans : List Span) : List Span :=
  spans.filter (·.primary)

/-- The names of the items of one message: those of the text if it names every
    item, otherwise what the spans mark. -/
def items (named : List String) (spans : List Span) : List String :=
  if named.length = (primaries spans).length then named
  else (primaries spans).map (·.marked)

/-- **One_Item_Per_Primary_Span**: no item of a group is lost and none is added,
    whether the text names the items or not. -/
theorem One_Item_Per_Primary_Span (named : List String) (spans : List Span) :
    (items named spans).length = (primaries spans).length := by
  unfold items
  split
  · assumption
  · simp

/-- **Grouping_Keeps_The_Total**: the total does not depend on how the compiler
    spreads the items over its messages. -/
theorem Grouping_Keeps_The_Total {I : Type} (messages : List (List I)) :
    messages.flatten.length = (messages.map List.length).sum := by
  induction messages with
  | nil => simp
  | cons m rest ih => simp [List.flatten_cons, List.length_append, ih]

end Theorems.Quality.DeadItems
