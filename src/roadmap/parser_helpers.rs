// Utility parsing helpers: parse_task_status, parse_duration, parse_priority

fn parse_task_status(s: &str) -> TaskStatus {
    let s = s.trim();
    TaskStatus::from_emoji(s).unwrap_or_else(|| match s.to_lowercase().as_str() {
        "planned" => TaskStatus::Planned,
        "in_progress" | "in progress" | "inprogress" => TaskStatus::InProgress,
        "completed" | "done" => TaskStatus::Completed,
        "blocked" => TaskStatus::Blocked,
        "deferred" => TaskStatus::Deferred,
        _ => TaskStatus::Planned,
    })
}

fn parse_duration(line: &str) -> Option<(Timestamp, Timestamp)> {
    // Parse format like "2025-08-20 to 2025-08-21"
    let date_regex = Regex::new(r"(\d{4}-\d{2}-\d{2})[^\d]+(\d{4}-\d{2}-\d{2})").ok()?;

    if let Some(captures) = date_regex.captures(line) {
        let start_str = captures.get(1)?.as_str();
        let end_str = captures.get(2)?.as_str();

        let start = format!("{start_str}T00:00:00Z").parse().ok()?;
        let end = format!("{end_str}T23:59:59Z").parse().ok()?;

        return Some((start, end));
    }

    None
}

fn parse_priority(line: &str) -> Option<Priority> {
    if line.contains("P0") || line.contains("CRITICAL") {
        Some(Priority::P0)
    } else if line.contains("P1") {
        Some(Priority::P1)
    } else if line.contains("P2") {
        Some(Priority::P2)
    } else {
        None
    }
}
