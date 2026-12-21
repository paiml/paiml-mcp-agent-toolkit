/-
  Theorems.Showcase.Tour — L5 universal bounds proofs for the 60s 60fps
  6-chapter 3D codebase tour (`showcase_mp4` & `pmat-showcase-wasm`).
-/

namespace Theorems.Showcase.Tour

/-- Total frames in a 60-second 60fps tour. -/
def totalFrames : Nat := 3600

/-- Frames per chapter (10 seconds × 60fps). -/
def framesPerChapter : Nat := 600

/-- Active chapter index in `[0, 5]` for any frame number. -/
def chapterOfFrame (frame : Nat) : Nat :=
  min 5 (frame / framesPerChapter)

/-- **Tour_Chapter_In_Range**: every frame maps to a valid chapter index `< 6`. -/
theorem Tour_Chapter_In_Range :
    ∀ frame : Nat, chapterOfFrame frame < 6 := by
  intro frame
  unfold chapterOfFrame
  omega

/-- **Tour_Chapter_Monotone**: advancing frames never moves backwards in chapters. -/
theorem Tour_Chapter_Monotone :
    ∀ f1 f2 : Nat, f1 ≤ f2 → chapterOfFrame f1 ≤ chapterOfFrame f2 := by
  intro f1 f2 hf
  unfold chapterOfFrame framesPerChapter
  omega

/-- **Tour_Chapter_Boundaries**: exact chapter transitions at 10s intervals. -/
theorem Tour_Chapter_Boundaries :
    chapterOfFrame 0 = 0 ∧
    chapterOfFrame 599 = 0 ∧
    chapterOfFrame 600 = 1 ∧
    chapterOfFrame 1200 = 2 ∧
    chapterOfFrame 1800 = 3 ∧
    chapterOfFrame 2400 = 4 ∧
    chapterOfFrame 3000 = 5 ∧
    chapterOfFrame 3599 = 5 := by
  decide

end Theorems.Showcase.Tour
