// IncrementalVerifier: the parser's validator, and the fixed offsets of loads and stores

impl IncrementalVerifier {
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Create a new instance.
    pub fn new() -> Result<Self> {
        Ok(Self)
    }

    /// Check that the module is valid (types, stack, alignment, indexes) and that no load or
    /// store has a fixed offset beyond the largest size of its memory. An address that is
    /// computed at run time is not checked.
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    pub fn verify_module(&self, binary: &[u8]) -> Result<VerificationResult> {
        let bodies = function_bodies(binary)?;
        let memories = module_memories(binary)?;
        let sizes: Vec<u64> = memories.iter().map(largest_size).collect();
        if let Err(error) = wasmparser::validate(binary) {
            return Ok(VerificationResult::TypeError {
                expected: "a valid module".to_string(),
                found: Some(error.to_string()),
            });
        }
        for body in &bodies {
            if let Some(outside) = access_outside_memory(body, &sizes)? {
                return Ok(outside);
            }
        }
        Ok(VerificationResult::Safe)
    }
}

fn function_bodies(binary: &[u8]) -> Result<Vec<FunctionBody<'_>>> {
    let mut bodies = Vec::new();
    for payload in Parser::new(0).parse_all(binary) {
        match payload? {
            Payload::Version {
                encoding: Encoding::Component,
                ..
            } => bail!("a component cannot be verified, only a module"),
            Payload::CodeSectionEntry(body) => bodies.push(body),
            _ => {}
        }
    }
    Ok(bodies)
}

/// The memories of the module in the order of their indexes: the imported ones come first.
pub(super) fn module_memories(binary: &[u8]) -> Result<Vec<MemoryType>> {
    let mut memories = Vec::new();
    for payload in Parser::new(0).parse_all(binary) {
        match payload? {
            Payload::ImportSection(imports) => memories.extend(imported_memories(imports)?),
            Payload::MemorySection(section) => {
                for memory in section {
                    memories.push(memory?);
                }
            }
            _ => {}
        }
    }
    Ok(memories)
}

fn imported_memories(imports: ImportSectionReader<'_>) -> Result<Vec<MemoryType>> {
    let mut memories = Vec::new();
    for import in imports.into_imports() {
        if let TypeRef::Memory(memory) = import?.ty {
            memories.push(memory);
        }
    }
    Ok(memories)
}

/// The declared maximum, or else the whole address space, because the memory can grow.
fn largest_size(memory: &MemoryType) -> u64 {
    let address_space = if memory.memory64 { u64::MAX } else { 1 << 32 };
    let page = 1u64 << memory.page_size_log2.unwrap_or(16);
    let maximum = memory.maximum.map(|pages| pages.saturating_mul(page));
    maximum.map_or(address_space, |bytes| bytes.min(address_space))
}

/// The first load or store that traps for every address, because its fixed offset alone is
/// outside the memory.
fn access_outside_memory(
    body: &FunctionBody<'_>,
    sizes: &[u64],
) -> Result<Option<VerificationResult>> {
    for operator in body.get_operators_reader()? {
        let Some(access) = memory_access(&operator?) else {
            continue;
        };
        let MemArgTarget::Memory(index) = access.target else {
            continue;
        };
        let size = sizes.get(index as usize).copied().unwrap_or(0);
        if access.offset.saturating_add(1 << access.max_align) > size {
            return Ok(Some(VerificationResult::OutOfBounds {
                offset: access.offset as usize,
                size: size as usize,
            }));
        }
    }
    Ok(None)
}

/// The arm of `memory_access` for one operator: its `memarg`, if it has one.
macro_rules! find_memarg {
    () => { None };
    ((memarg $bound:ident) $($rest:tt)*) => { Some(*$bound) };
    (($other:ident $bound:ident) $($rest:tt)*) => { find_memarg!($($rest)*) };
}

/// `memory_access` over the parser's own list of operators, so that a new load or store
/// cannot be forgotten.
macro_rules! define_memory_access {
    ($( @$proposal:ident $op:ident $({ $($arg:ident: $argty:ty),* })? => $visit:ident ($($ann:tt)*) )*) => {
        /// Where the operator loads from or stores to, if it does.
        fn memory_access(operator: &Operator<'_>) -> Option<MemArg> {
            match operator {
                $( Operator::$op $({ $($arg),* })? => {
                    $($( let _ = $arg; )*)?
                    find_memarg!($($(($arg $arg))*)?)
                } )*
                _ => None,
            }
        }
    };
}
wasmparser::for_each_operator!(define_memory_access);

impl VerificationResult {
    #[must_use]
    #[provable_contracts_macros::contract("pmat-core.yaml", equation = "check_compliance")]
    /// Is safe.
    pub fn is_safe(&self) -> bool {
        matches!(self, VerificationResult::Safe)
    }
}
