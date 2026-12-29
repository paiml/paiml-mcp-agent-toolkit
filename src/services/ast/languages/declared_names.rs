//! The names that one line of C or C++ declares.

/// The word behind `keyword`, without the brace or semicolon that ends it.
#[cfg(feature = "c-ast")]
pub(super) fn word_after(line: &str, keyword: &str) -> Option<String> {
    let words: Vec<&str> = line.split_whitespace().collect();
    words
        .windows(2)
        .filter(|pair| pair[0] == keyword)
        .map(|pair| pair[1].trim_end_matches(['{', ';']))
        .find(|name| !name.is_empty())
        .map(str::to_string)
}

/// The new name of a `typedef`: the last word before the semicolon.
pub(super) fn typedef_name(line: &str) -> Option<String> {
    let declared = line.split(';').next()?;
    declared.split_whitespace().last().map(str::to_string)
}
