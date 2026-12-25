# Provability and proof annotations

Two commands. Neither of them proves anything: they read the source and look for known patterns.

## Which functions are easy to prove

```bash
pmat analyze provability
```

Each function gets a score from four parts: can a value be missing, are bounds known, is memory
shared, and does it change anything outside of itself.

```text
Total functions analyzed: 5

Score Distribution:
  High (≥80%): 2 functions
  Medium (50-79%): 1 functions
  Low (<50%): 2 functions

Lowest Scoring Functions
  find_duplicates (tool.py:1) — 20.0% — verified: none verified
  read (src/lib.rs:27) — 45.0% — verified: BoundsCheck(85%)
```

"Verified" with a percentage is the word of the command for a pattern that it found. It is not a
proof: `read` in this example takes a raw pointer without a check.

`--high-confidence-only` leaves out uncertain results.

## Which properties the source shows

```bash
pmat analyze proof-annotations
```

It lists the functions whose signature shows a property, such as memory safety:

```text
Total proofs: 6
Proofs by property type:
  MemorySafety: 3
  ThreadSafety: 3
```

`--property-type memory-safety` shows one property.

Both commands have `--format summary`, `full`, `json`, `markdown` and `sarif`.
