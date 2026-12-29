/// Extract Python class name if unused
fn extract_python_class_name_if_unused(lines: &[&str], trimmed: &str) -> Option<String> {
    let class_name = extract_python_class_name(trimmed);
    if !class_name.is_empty() && !is_type_used_in_file(lines, &class_name) {
        Some(class_name)
    } else {
        None
    }
}

/// The function that `keyword` declares on this line, unless the file calls it.
fn uncalled_function(lines: &[&str], line: &str, keyword: &str) -> Option<String> {
    let name = name_before_parenthesis(line, keyword);
    (!name.is_empty() && !is_function_called_in_file(lines, &name)).then_some(name)
}

/// The type that `keyword` declares on this line, unless the file uses it.
fn unused_type(lines: &[&str], line: &str, keyword: &str) -> Option<String> {
    let name = word_behind(line, keyword);
    (!name.is_empty() && !is_type_used_in_file(lines, &name)).then_some(name)
}

/// What stands between `keyword` and the next opening parenthesis, or nothing.
fn name_before_parenthesis(line: &str, keyword: &str) -> String {
    let name = line.split_once(keyword).and_then(|(_, rest)| rest.split_once('('));
    name.map(|(name, _)| name.trim()).unwrap_or_default().to_string()
}

/// The word behind `keyword`, or nothing.
fn word_behind(line: &str, keyword: &str) -> String {
    let rest = line.split_once(keyword).map(|(_, rest)| rest);
    let word = rest.and_then(|rest| rest.split_whitespace().next());
    word.unwrap_or_default().to_string()
}

fn extract_python_class_name(line: &str) -> String {
    if let Some(start) = line.find("class ") {
        let after_class = line.get(start + 6..).unwrap_or_default();
        if let Some(colon_pos) = after_class.find(':') {
            after_class
                .get(..colon_pos)
                .unwrap_or_default()
                .trim()
                .split('(')
                .next()
                .unwrap_or("")
                .trim()
                .to_string()
        } else {
            after_class
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_string()
        }
    } else {
        String::with_capacity(1024)
    }
}

fn is_function_called_in_file(lines: &[&str], function_name: &str) -> bool {
    let call_pattern = format!("{function_name}(");
    lines.iter().any(|line| line.contains(&call_pattern))
}

fn is_type_used_in_file(lines: &[&str], type_name: &str) -> bool {
    lines.iter().any(|line| {
        line.contains(type_name)
            && (line.contains(&format!("new {type_name}"))
                || line.contains(&format!(": {type_name}"))
                || line.contains(&format!("<{type_name}>")))
    })
}

