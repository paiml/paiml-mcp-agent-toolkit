/// Whether the Markdown file has a heading, or an HTML element, with the name `anchor`.
/// Every anchor was valid, and the summary said "All documentation links are valid!".
async fn validate_anchor(
    file: &Path,
    anchor: &str,
) -> (ValidationStatus, Option<String>, Option<u16>) {
    // "#", "#top" and the line numbers of a code host need no heading.
    let line_number = Regex::new(r"^L\d+(C\d+)?(-L\d+(C\d+)?)?$").expect("a valid regex");
    if anchor.is_empty() || anchor == "top" || line_number.is_match(anchor) {
        return (ValidationStatus::Valid, None, None);
    }
    let missing = match tokio::fs::read_to_string(file).await {
        Ok(text) if anchors(&text).contains(&comparable(anchor)) => {
            return (ValidationStatus::Valid, None, None)
        }
        Ok(_) => format!("No heading for #{anchor} in {}", file.display()),
        Err(error) => format!("Cannot read {}: {error}", file.display()),
    };
    (ValidationStatus::NotFound, Some(missing), None)
}

/// The names that a link can use in a Markdown text, in their comparable form.
fn anchors(text: &str) -> std::collections::HashSet<String> {
    let html = Regex::new(r"(?is)<h[1-6][^>]*>(.*?)</h[1-6]>").expect("a valid regex");
    let named = Regex::new(r#"(?i)\b(?:id|name)\s*=\s*["']([^"']+)["']"#).expect("a valid regex");
    let custom = Regex::new(r"\{[^}]*#([\w-]+)[^}]*\}").expect("a valid regex");
    let mut headings: Vec<String> = html
        .captures_iter(text)
        .map(|heading| heading[1].to_string())
        .collect();
    let mut lines = text.lines().map(|line| line.trim_start_matches([' ', '>'])).peekable();
    while let Some(line) = lines.next() {
        let underline = |line: &&str| {
            let line = line.trim_end();
            !line.is_empty() && (line.chars().all(|c| c == '=') || line.chars().all(|c| c == '-'))
        };
        if line.starts_with('#') || lines.peek().is_some_and(underline) {
            headings.push(line.trim_matches(['#', ' ']).to_string());
        }
    }

    let mut names: std::collections::HashSet<String> = named
        .captures_iter(text)
        .chain(custom.captures_iter(text))
        .map(|name| comparable(&name[1]))
        .collect();
    let mut seen = std::collections::HashMap::new();
    for heading in headings {
        let name = comparable(&custom.replace_all(&heading, ""));
        // The second heading with the same text is "text-1", the third "text-2".
        let count = seen.entry(name.clone()).or_insert(0_usize);
        if *count > 0 {
            names.insert(format!("{name}-{count}"));
        }
        *count += 1;
        names.insert(name);
    }
    names
}

/// The letters, digits and single hyphens of a heading or an anchor. The sites that show
/// Markdown differ in the details, such as emoji and doubled hyphens; those are left out, so
/// a link that works is never reported.
fn comparable(text: &str) -> String {
    let link = Regex::new(r"\[([^\]]*)\]\([^)]*\)").expect("a valid regex");
    let markup = Regex::new(r"<[^>]*>|&#?\w+;|:[a-z0-9_+-]+:").expect("a valid regex");
    let text = percent_decode(text).to_lowercase();
    let text = link.replace_all(&text, "$1");
    let text = markup.replace_all(&text, "");
    let words: Vec<String> = text
        .split(|c: char| c.is_whitespace() || c == '-')
        .map(|word| word.chars().filter(|c| c.is_alphanumeric()).collect::<String>())
        .filter(|word| !word.is_empty())
        .collect();
    words.join("-")
}

/// `%C3%A9` as `é`. What is not such a code stays as it is.
fn percent_decode(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        let code = tail.get(..2).and_then(|hex| std::str::from_utf8(hex).ok());
        let code = code.and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match code.filter(|_| first == b'%') {
            Some(byte) => {
                bytes.push(byte);
                rest = &tail[2..];
            }
            None => {
                bytes.push(first);
                rest = tail;
            }
        }
    }
    String::from_utf8(bytes).unwrap_or_else(|_| text.to_string())
}

#[cfg_attr(coverage_nightly, coverage(off))]
#[cfg(test)]
mod anchor_tests {
    use super::*;

    const TEXT: &str = "\
# The `pmat verify` command

- [Go](#go)

## 🚀 Quick start
## Quick start
### A & B: what's new?
Under
-----
<h2 align=\"center\">
  In <b>HTML</b>
</h2>
<a name=\"Old-Name\"></a>
## Custom {#my-own-id}
## See [the guide](guide.md)
### snake_case_name
## Überblick
";

    #[tokio::test]
    async fn an_anchor_needs_a_heading() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("a.md");
        std::fs::write(&file, TEXT).expect("a.md");
        for anchor in [
            "the-pmat-verify-command",
            "-quick-start",
            "quick-start",
            "quick-start-1",
            "a--b-whats-new",
            "under",
            "in-html",
            "old-name",
            "my-own-id",
            "custom",
            "see-the-guide",
            "snake_case_name",
            "%C3%BCberblick",
            "",
            "top",
            "L10-L20",
        ] {
            let (status, error, _) = validate_anchor(&file, anchor).await;
            assert_eq!(status, ValidationStatus::Valid, "#{anchor}: {error:?}");
        }
        for anchor in ["go", "quick-start-2", "quickstart", "the-guide"] {
            let (status, error, _) = validate_anchor(&file, anchor).await;
            assert_eq!(status, ValidationStatus::NotFound, "#{anchor}");
            assert!(error.is_some_and(|error| error.contains(anchor)));
        }
    }

    #[tokio::test]
    async fn the_anchor_of_a_link_to_another_file_is_checked() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.md"), TEXT).expect("a.md");
        let links = "[a](a.md#under) [b](a.md#nothing) [c](#here) [m](mailto:a@example.com)\n";
        std::fs::write(dir.path().join("b.md"), links).expect("b.md");
        let summary = DocValidator::default().validate_directory(dir.path()).await;
        let summary = summary.expect("summary");
        // a.md links to its own "#go" and to a file that is not there.
        assert_eq!(summary.broken_links, 4);
        assert_eq!((summary.valid_links, summary.skipped_links), (1, 1));
    }
}
