#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod shadow_stack_tests {
    use super::*;

    // ==================== ShadowStack Tests ====================

    // ==================== StackFrame Tests ====================

    #[test]
    fn test_stack_frame_clone() {
        let frame = StackFrame {
            function_index: 42,
            instruction_offset: 100,
        };
        let cloned = frame.clone();
        assert_eq!(frame.function_index, cloned.function_index);
        assert_eq!(frame.instruction_offset, cloned.instruction_offset);
    }

    // ==================== ProfileAggregator Tests ====================

    // ==================== categorize_for_profiling Tests ====================

    #[test]
    fn test_categorize_control_flow() {
        use wasmparser::Operator;

        assert!(matches!(
            categorize_for_profiling(&Operator::Block {
                blockty: wasmparser::BlockType::Empty
            }),
            InstructionCategory::ControlFlow
        ));
        assert!(matches!(
            categorize_for_profiling(&Operator::Loop {
                blockty: wasmparser::BlockType::Empty
            }),
            InstructionCategory::ControlFlow
        ));
        assert!(matches!(
            categorize_for_profiling(&Operator::If {
                blockty: wasmparser::BlockType::Empty
            }),
            InstructionCategory::ControlFlow
        ));
        assert!(matches!(
            categorize_for_profiling(&Operator::Br { relative_depth: 0 }),
            InstructionCategory::ControlFlow
        ));
        assert!(matches!(
            categorize_for_profiling(&Operator::Return),
            InstructionCategory::ControlFlow
        ));
    }

    #[test]
    fn test_categorize_memory() {
        use wasmparser::{MemArg, Operator};

        let memarg = MemArg {
            align: 2,
            max_align: 2,
            offset: 0,
            target: wasmparser::MemArgTarget::Memory(0),
            ordering: None,
        };
        assert!(matches!(
            categorize_for_profiling(&Operator::I32Load { memarg }),
            InstructionCategory::Memory
        ));
        assert!(matches!(
            categorize_for_profiling(&Operator::I32Store { memarg }),
            InstructionCategory::Memory
        ));
        assert!(matches!(
            categorize_for_profiling(&Operator::MemoryGrow { mem: 0 }),
            InstructionCategory::Memory
        ));
    }

    #[test]
    fn test_categorize_arithmetic() {
        use wasmparser::Operator;

        assert!(matches!(
            categorize_for_profiling(&Operator::I32Add),
            InstructionCategory::Arithmetic
        ));
        assert!(matches!(
            categorize_for_profiling(&Operator::I32Sub),
            InstructionCategory::Arithmetic
        ));
        assert!(matches!(
            categorize_for_profiling(&Operator::I64Mul),
            InstructionCategory::Arithmetic
        ));
        assert!(matches!(
            categorize_for_profiling(&Operator::F32Div),
            InstructionCategory::Arithmetic
        ));
    }

    #[test]
    fn test_categorize_call() {
        use wasmparser::Operator;

        assert!(matches!(
            categorize_for_profiling(&Operator::Call { function_index: 0 }),
            InstructionCategory::Call
        ));
    }

    #[test]
    fn test_categorize_other() {
        use wasmparser::Operator;

        assert!(matches!(
            categorize_for_profiling(&Operator::Nop),
            InstructionCategory::Other
        ));
        assert!(matches!(
            categorize_for_profiling(&Operator::I32Const { value: 0 }),
            InstructionCategory::Other
        ));
    }
}
