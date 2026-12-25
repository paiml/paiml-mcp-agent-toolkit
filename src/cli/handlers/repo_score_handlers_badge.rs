// Badge generation and README update functions for repo-score
// Included from repo_score_handlers.rs — no `use` imports or inner attributes

/// Update README.md with repository health badge
fn update_readme_badge(repo_path: &Path, score: &RepoScore) -> Result<()> {
    let readme_path = repo_path.join("README.md");

    if !readme_path.exists() {
        println!("⚠️  README.md not found - skipping badge update");
        return Ok(());
    }

    let content = fs::read_to_string(&readme_path).context("Failed to read README.md")?;

    let badge_url = generate_badge_url(score);
    let end = line_end(&content);
    let badge_markdown = format!(
        "<!-- PMAT-REPO-SCORE:START -->{end}![Repository Health]({badge_url}){end}<!-- PMAT-REPO-SCORE:END -->"
    );

    let updated = if content.contains("<!-- PMAT-REPO-SCORE:START -->") {
        // Replace existing badge
        replace_badge_section(&content, &badge_markdown)
    } else {
        // Insert badge after main heading
        insert_badge_after_title(&content, &badge_markdown)
    };

    fs::write(&readme_path, updated).context("Failed to write updated README.md")?;

    println!("✅ Updated README.md with repository health badge");

    Ok(())
}

/// Generate shields.io badge URL from repository score
fn generate_badge_url(score: &RepoScore) -> String {
    let final_score = score.total_score.round() as u8;
    let max_score = 100;

    let color = match score.grade {
        Grade::APlus | Grade::A => "brightgreen",
        Grade::AMinus | Grade::BPlus => "green",
        Grade::B => "yellow",
        Grade::C => "orange",
        Grade::D | Grade::F => "red",
    };

    // URL encode the grade (e.g., "A+" -> "A%2B")
    let grade_str = score.grade.as_str();
    let encoded_grade = grade_str.replace('+', "%2B");

    format!(
        "https://img.shields.io/badge/repo%20health-{}%2F{}%20({})-{}?style=flat-square",
        final_score, max_score, encoded_grade, color
    )
}

/// Replace existing badge section in README
fn replace_badge_section(content: &str, new_badge: &str) -> String {
    let start_marker = "<!-- PMAT-REPO-SCORE:START -->";
    let end_marker = "<!-- PMAT-REPO-SCORE:END -->";

    if let Some(start) = content.find(start_marker) {
        if let Some(end) = content.get(start..).unwrap_or_default().find(end_marker) {
            let end_pos = start + end + end_marker.len();
            let mut result = String::with_capacity(content.len());
            result.push_str(content.get(..start).unwrap_or_default());
            result.push_str(new_badge);
            result.push_str(content.get(end_pos..).unwrap_or_default());
            return result;
        }
    }

    // Fallback: append at end if markers found but parsing failed
    format!("{}\n\n{}", content, new_badge)
}

fn line_end(content: &str) -> &'static str {
    if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

/// Insert badge after main title (first # heading), or at the top. Everything else stays as it is.
fn insert_badge_after_title(content: &str, badge: &str) -> String {
    let end = line_end(content);
    let Some(at) = end_of_title(content) else {
        return format!("{badge}{end}{end}{content}");
    };
    let (title, rest) = content.split_at(at);
    let title_end = if title.ends_with('\n') { "" } else { end };
    let blank_line = if rest.is_empty() || rest.starts_with(['\r', '\n']) {
        ""
    } else {
        end
    };
    format!("{title}{title_end}{end}{badge}{end}{blank_line}{rest}")
}

/// Where the line after the first `# ` heading starts. A `# ` in a code block is a comment,
/// and a line with more than three spaces in front is code.
fn end_of_title(content: &str) -> Option<usize> {
    let (mut blocks, mut offset) = (crate::utils::markdown::CodeBlocks::default(), 0);
    content.split_inclusive('\n').find_map(|line| {
        offset += line.len();
        let text = line.trim_start_matches(' ');
        let title = text.starts_with("# ") && line.len() - text.len() <= 3;
        (!blocks.contains(line) && title).then_some(offset)
    })
}
