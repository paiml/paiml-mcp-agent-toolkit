// PTX standalone file chunker
// Extracts .entry and .func blocks from PTX assembly files

fn chunk_ptx_file(source: &str) -> Result<Vec<CodeChunk>, String> {
    // .entry (kernel) and .func (device function). Metadata lines (.version, .target)
    // are available in the file-level content if needed.
    let is_function = |line: &str| {
        let line = line.strip_prefix(".visible ").unwrap_or(line);
        line.starts_with(".entry") || line.starts_with(".func")
    };
    let lines: Vec<&str> = source.lines().collect();
    let mut chunks = Vec::new();
    let mut next = 0;
    while let Some(ahead) = lines[next..]
        .iter()
        .position(|line| is_function(line.trim()))
    {
        let start = next + ahead;
        next = start + ptx_body_length(&lines[start..]);
        let content: String = lines[start..next].join("\n");
        chunks.push(CodeChunk {
            chunk_type: ChunkType::Function,
            chunk_name: extract_ptx_kernel_name(lines[start].trim()),
            language: "ptx".to_string(),
            start_line: start + 1, // 1-indexed
            end_line: next,
            content_checksum: format!("{:x}", md5_hash(content.as_bytes())),
            content,
        });
    }
    Ok(chunks)
}

/// How many lines there are up to the brace that closes the first one.
fn ptx_body_length(lines: &[&str]) -> usize {
    let mut depth = 0;
    let mut has_body = false;
    let end = lines.iter().position(|line| {
        depth += crate::utils::words::brace_balance(line);
        has_body |= line.contains('{');
        has_body && depth <= 0
    });
    end.map_or(lines.len(), |end| end + 1)
}

/// Extract kernel/function name from PTX declaration line
fn extract_ptx_kernel_name(line: &str) -> String {
    // Patterns:
    //   .entry vector_add(...) {
    //   .visible .entry kernel_name(...)
    //   .func (.reg .f32 result) warp_reduce(.reg .f32 val)
    //   .visible .func func_name(...)
    let line = line.trim();

    // Remove visibility prefix
    let line = line.strip_prefix(".visible").map_or(line, str::trim);

    // Remove .entry/.func prefix
    let after_keyword = if let Some(rest) = line.strip_prefix(".entry") {
        rest.trim()
    } else if let Some(rest) = line.strip_prefix(".func") {
        let rest = rest.trim();
        // .func may have return type: .func (.reg .f32 result) name(...)
        if rest.starts_with('(') {
            // Skip return type in parens
            if let Some(close) = rest.find(')') {
                rest[close + 1..].trim()
            } else {
                rest
            }
        } else {
            rest
        }
    } else {
        line
    };

    // Extract name before '(' or end of line
    after_keyword
        .split(|c: char| c == '(' || c.is_whitespace())
        .next()
        .unwrap_or("unknown")
        .to_string()
}

/// Simple hash for PTX content checksums
fn md5_hash(data: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in data {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}
