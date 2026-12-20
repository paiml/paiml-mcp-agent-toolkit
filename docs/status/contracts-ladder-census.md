# Contracts Verification Ladder Census

Generated from `pv census contracts/` and `pv proof-status contracts/` at commit `944e93dc58c` (#2628).

## `pv census contracts/`
```text
== pv census (ONT-001 ONT-1) ==
contracts: 186 parsed (186 file(s), 0 parse error(s), 0 quarantined)
id_set_sha256: b0ee4059197dec0c1f1aa9a4b9ab4720de218ce7a631f41cdb971de81eb3d47a
no_falsification_tests: 140   unwalked: 1   (#5291)

by_anchoring
  unanchored    185   (no entity: — a law, pattern or policy; optional by R-5)
  class           0   (entity: {type} — a shape over every entity of that type)
  instance        1   (entity: {type, ref} — one named thing)

by_entity_type
  readme                            1

by_kind
  kernel                            2
  pattern                          21
  registry                         41
  schema                          122
```

## `pv proof-status contracts/` (summary)
```text
  rattle-antt-v1                      L1      0     2    0    0    0/3                -
  readme-root                         L1      0     2    0    0    0/1                -
  release-assets-immutable-v1         L1      0     0    0    0    0/0                -
  roadmap-fragments-v1                L2      8     8    0    0    0/5                -
  roadmap-writer-lock-v1              L2      7     7    0    0    0/3                -
  tdg-grade-order-v1                  L2      5     6    0    0    0/4                -
  ticket-quality-rubric-v1            L1      0     4    0    0    0/4                -
  verdict-hygiene-v1                  L2      2     2    0    0    0/2                -
  verify-verdict-v1                   L1      0     3    0    0    0/2                -
  verifying-trace-cache-v1            L2      2     2    0    0    0/3                -
  work-ladder-claim-v1                L1      0     3    0    0    0/3                -
  workspace-scoring-v1                L1      0     0    0    0    0/3                -

Kernel Classes:
  A (GQA+RMSNorm+SiLU+SwiGLU+RoPE): min=L1, 0 contracts, gaps
  B (MHA+LayerNorm+GELU+AbsPos): min=L1, 0 contracts, gaps
  C (MHA+LayerNorm+GELU+ALiBi): min=L1, 0 contracts, gaps
  D (LayerNorm+GELU+SiLU+GQA): min=L1, 0 contracts, gaps
  E (RMSNorm+SwiGLU+GQA): min=L1, 0 contracts, gaps

Totals: 170 obligations (0 N/A, never counted as proved), 287 tests, 13 kani, 0 lean claimed (0 grounded), 0/166 bound
L4 evidence: 0 contract(s) self-declared and excluded from L4 (ONT-2a andon); grounded means a theorem the equation names that a green, fresh discharge-summary.json lists (EV-8b), or with no summary a sorry-free in-tree Lean theorem
L4 source: self-declared (no discharge-summary.json; in-tree .lean scan)

By kind:  kernel=2  registry=41  pattern=21  schema=122
```
