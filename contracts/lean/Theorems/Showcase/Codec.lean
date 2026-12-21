/-
  Theorems.Showcase.Codec — L5 universal bounds proofs for the `PMATGR3D`
  binary 3D graph wire format (`contracts/repo-showcase-v1.yaml`).

  Header = 16 bytes, each node record = 32 bytes, each edge record = 8 bytes.
-/

namespace Theorems.Showcase.Codec

/-- Header size in bytes for `PMATGR3D` v1. -/
def headerBytes : Nat := 16

/-- Byte stride per `Node3d` record. -/
def nodeStride : Nat := 32

/-- Byte stride per directed edge `(u32, u32)` record. -/
def edgeStride : Nat := 8

/-- Minimum valid byte length for a payload containing `n` nodes and `e` edges. -/
def minPayloadBytes (n e : Nat) : Nat :=
  headerBytes + n * nodeStride + e * edgeStride

/-- **Codec_Node_In_Bounds**: for every node index `i < n`, its 32-byte slice
    lies strictly within `minPayloadBytes n e` (zero out-of-bounds reads). -/
theorem Codec_Node_In_Bounds :
    ∀ n e i : Nat, i < n →
      headerBytes + i * nodeStride + nodeStride ≤ minPayloadBytes n e := by
  intro n e i hi
  simp only [minPayloadBytes, headerBytes, nodeStride, edgeStride]
  omega

/-- **Codec_Edge_In_Bounds**: for every edge index `j < e`, its 8-byte slice
    lies strictly within `minPayloadBytes n e`. -/
theorem Codec_Edge_In_Bounds :
    ∀ n e j : Nat, j < e →
      headerBytes + n * nodeStride + j * edgeStride + edgeStride ≤ minPayloadBytes n e := by
  intro n e j hj
  simp only [minPayloadBytes, headerBytes, nodeStride, edgeStride]
  omega

/-- **Codec_Payload_Monotone**: adding nodes or edges never shrinks the
    required payload size. -/
theorem Codec_Payload_Monotone :
    ∀ n1 n2 e1 e2 : Nat, n1 ≤ n2 → e1 ≤ e2 →
      minPayloadBytes n1 e1 ≤ minPayloadBytes n2 e2 := by
  intro n1 n2 e1 e2 hn he
  simp only [minPayloadBytes, headerBytes, nodeStride, edgeStride]
  omega

end Theorems.Showcase.Codec
