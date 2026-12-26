// Detection helpers for BigOAnalyzer
// This file is include!()'d into big_o_analyzer.rs scope.
// NO use imports or #! inner attributes allowed.

impl BigOAnalyzer {
    fn get_loop_keywords(language: &str) -> Vec<&'static str> {
        match language {
            "rust" => vec!["for", "while", "loop"],
            "javascript" | "typescript" => vec!["for", "while", "do"],
            "python" => vec!["for", "while"],
            _ => vec!["for", "while"],
        }
    }

    /// The function without its signature. In C and Java `int add(int a) {` looks like
    /// a call of `add`, so every function seemed to be recursive (GH-2761).
    fn after_signature<'a>(function: &'a str, language: &str) -> &'a str {
        let body = function.find('{').filter(|_| language != "python");
        body.and_then(|at| function.get(at..)).unwrap_or(function)
    }

    /// True when `line` calls `function_name` somewhere other than its own
    /// definition.
    ///
    /// #661: the old test was `contains(name) && !starts_with("fn")`. Because
    /// the analyzed text began at the function's *name*, its first line always
    /// contained the name and never started with "fn" — so every function
    /// looked recursive, `determine_time_complexity` returned `unknown()` with
    /// confidence 0, the averaged confidence fell to 45, and the whole function
    /// was dropped below the default threshold of 50. That is why `analyze
    /// big-o` reported "Total Functions Analyzed: 0" on files whose functions
    /// contain no loops.
    fn detect_recursive_call(line: &str, function_name: &str) -> bool {
        if function_name.is_empty() {
            return false;
        }
        let needle = format!("{function_name}(");
        let mut from = 0usize;
        while let Some(rel) = line.get(from..).and_then(|tail| tail.find(&needle)) {
            let at = from + rel;
            let before = line.get(..at).unwrap_or_default().trim_end();
            if !Self::is_definition_keyword_suffix(before) {
                return true;
            }
            from = at + needle.len();
        }
        false
    }

    /// Does `before` end with the keyword that introduces a definition of the
    /// name that follows it (so the occurrence is the definition, not a call)?
    fn is_definition_keyword_suffix(before: &str) -> bool {
        ["fn", "def", "func", "function", "fun"]
            .iter()
            .any(|kw| before.ends_with(kw))
    }

    fn detect_sorting_operation(line: &str) -> bool {
        let trimmed = line.trim();
        trimmed.contains(".sort(") || trimmed.contains("sort(")
    }

    fn detect_binary_search(line: &str) -> bool {
        let trimmed = line.trim();
        trimmed.contains("binary_search") || trimmed.contains("binarySearch")
    }

    fn detect_rust_iterator_patterns(function_body: &str) -> bool {
        let linear_patterns = [
            ".iter()",
            ".into_iter()",
            ".sum()",
            ".collect()",
            ".map(",
            ".filter(",
            ".fold(",
            ".reduce(",
            ".for_each(",
            ".find(",
            ".any(",
            ".all(",
        ];

        linear_patterns
            .iter()
            .any(|pattern| function_body.contains(pattern))
    }

    /// `trimmed` begins with `keyword` as a whole word.
    fn starts_with_keyword(trimmed: &str, keyword: &str) -> bool {
        trimmed.strip_prefix(keyword).is_some_and(|rest| {
            rest.is_empty()
                || !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '!')
        })
    }

    /// Does a loop begin on this line? A word boundary is required: `format!(..)`
    /// starts with "for". In Rust a loop can have a name: `'outer: for`.
    fn is_loop(line: &str, language: &str) -> bool {
        let named = line
            .strip_prefix('\'')
            .and_then(|rest| rest.split_once(": "));
        let line = named.map_or(line, |(_, rest)| rest);
        let mut keywords = Self::get_loop_keywords(language).into_iter();
        keywords.any(|keyword| Self::starts_with_keyword(line, keyword))
    }

    /// The function without its comments and strings, line by line.
    fn code_only(function: &str, language: &str) -> String {
        use crate::cli::analysis::symbol_table::{mask_non_code, CommentSyntax};
        use crate::cli::language_analyzer::PythonAnalyzer;
        if language == "python" {
            let mut docstring = None;
            let lines = function.lines();
            return lines
                .map(|line| PythonAnalyzer::live_code(line, &mut docstring) + "\n")
                .collect();
        }
        let syntax = match language {
            "go" => CommentSyntax::Go,
            _ => CommentSyntax::CStyle,
        };
        String::from_utf8_lossy(&mask_non_code(function, syntax)).into_owned()
    }

    /// Follows the braces of a line in `open`. Returns the lowest value on the way.
    fn count_braces(text: &str, open: &mut usize) -> usize {
        let mut lowest = *open;
        for brace in text.chars().filter(|c| matches!(c, '{' | '}')) {
            *open = if brace == '{' {
                *open + 1
            } else {
                open.saturating_sub(1)
            };
            lowest = lowest.min(*open);
        }
        lowest
    }

    /// How many loops are inside of each other at the deepest place. A loop ends where
    /// its own block ends: in Python by the indentation, elsewhere at its `}`, or at the
    /// `;` of `for (…) x();` (GH-2761).
    fn calculate_loop_depth(function_body: &str, language: &str) -> usize {
        let code = Self::code_only(function_body, language);
        // For each open loop: its indentation in Python, elsewhere the `{` open before it.
        let mut open: Vec<usize> = Vec::new();
        let (mut braces, mut deepest) = (0usize, 0);

        for line in code.lines().filter(|line| !line.trim().is_empty()) {
            let text = line.trim();
            let is_loop = Self::is_loop(text, language);
            if language == "python" {
                let indent = line.len() - line.trim_start().len();
                open.retain(|loop_indent| *loop_indent < indent);
                open.extend(is_loop.then_some(indent));
                deepest = deepest.max(open.len());
                continue;
            }
            let before = braces;
            let lowest = Self::count_braces(text, &mut braces);
            if is_loop {
                deepest = deepest.max(open.len() + 1);
                let ends_here = braces <= before && text.ends_with(['}', ';']);
                open.extend((!ends_here).then_some(before));
            } else if text.contains('}') {
                open.retain(|loop_braces| *loop_braces < lowest);
            } else if text.ends_with(';') {
                open.retain(|loop_braces| *loop_braces < braces);
            }
        }

        deepest
    }

    fn determine_time_complexity(max_loop_depth: usize, has_recursion: bool) -> ComplexityBound {
        if has_recursion && max_loop_depth == 0 {
            return ComplexityBound::unknown();
        }

        match max_loop_depth {
            0 => ComplexityBound::constant().with_confidence(90),
            1 => ComplexityBound::linear().with_confidence(80),
            2 => ComplexityBound::quadratic().with_confidence(75),
            3 => ComplexityBound::polynomial(3, 1).with_confidence(70),
            n => ComplexityBound::polynomial(n as u32, 1).with_confidence(60),
        }
    }

    fn detect_space_complexity(function_body: &str) -> (ComplexityBound, bool) {
        let space_indicators = [
            "Vec::new",
            "vec!",
            "HashMap::new",
            "HashSet::new",
            "BTreeMap::new",
            "[]",
        ];

        let has_allocation = space_indicators
            .iter()
            .any(|indicator| function_body.contains(indicator));

        if has_allocation {
            (ComplexityBound::linear().with_confidence(70), true)
        } else {
            (ComplexityBound::constant().with_confidence(90), false)
        }
    }
}
