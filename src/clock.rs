//! Dates and times. chrono is going to be replaced (GH-2470). This file reads the dates that
//! are stored. Its tests pin the format strings in the source, JSON, RFC 3339 and what `{}`
//! prints, so that files and output stay as they are with another library.

use chrono::{DateTime, Utc};

/// A date that pmat, git or GitHub stored: RFC 3339 with `Z` or an offset.
#[must_use]
pub(crate) fn read(text: &str) -> Option<DateTime<Utc>> {
    let date = DateTime::parse_from_rfc3339(text).ok()?;
    Some(date.with_timezone(&Utc))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, NaiveDateTime, SecondsFormat};
    use std::collections::BTreeSet;

    /// The format strings, and what each makes of `moment(678_901_234)`.
    const FORMATS: [(&str, &str); 14] = [
        ("%H:%M:%S", "03:04:05"),
        ("%Y", "2026"),
        ("%Y%m%d%H%M%S", "20260102030405"),
        ("%Y%m%d-%H%M%S", "20260102-030405"),
        ("%Y%m%dT%H%M%S", "20260102T030405"),
        ("%Y%m%d_%H%M%S", "20260102_030405"),
        ("%Y-%m-%d", "2026-01-02"),
        ("%Y-%m-%d %H:%M", "2026-01-02 03:04"),
        ("%Y-%m-%d %H:%M UTC", "2026-01-02 03:04 UTC"),
        ("%Y-%m-%d %H:%M:%S", "2026-01-02 03:04:05"),
        ("%Y-%m-%d %H:%M:%S UTC", "2026-01-02 03:04:05 UTC"),
        ("%Y-%m-%dT%H:%M", "2026-01-02T03:04"),
        ("%Y-%m-%dT%H:%M:%S", "2026-01-02T03:04:05"),
        ("%Y-%m-%dT%H:%M:%SZ", "2026-01-02T03:04:05Z"),
    ];

    fn moment(nanos: u32) -> DateTime<Utc> {
        DateTime::from_timestamp(1_767_323_045, nanos).expect("a moment")
    }

    #[test]
    fn text_formats_stay_as_they_are() {
        for (format, text) in FORMATS {
            assert_eq!(moment(678_901_234).format(format).to_string(), text);
        }
    }

    /// The date formats among the strings of a source text, also those in a constant.
    fn formats_in(text: &str) -> BTreeSet<String> {
        let call = r#"\.format\(\s*"([^"{]*%[^"]*)"\s*\)"#;
        let string = r#""([^"{\n]*(?:%Y|%H:%M)[^"\n]*)""#;
        let mut found = BTreeSet::new();
        for pattern in [call, string] {
            let pattern = regex::Regex::new(pattern).expect("pattern");
            found.extend(pattern.captures_iter(text).map(|hit| hit[1].to_string()));
        }
        found
    }

    /// A format that is not in the table above would change unseen.
    #[test]
    fn every_format_in_the_source_is_pinned() {
        let seen = formats_in("const DAY: &str = \"%d/%m/%Y\"; date.format(\"%b %d\")");
        assert_eq!(seen, ["%b %d", "%d/%m/%Y"].map(String::from).into());
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut used = BTreeSet::new();
        for file in walkdir::WalkDir::new(source).into_iter().flatten() {
            let path = file.path();
            if path.extension().is_some_and(|end| end == "rs") && !path.ends_with("src/clock.rs") {
                used.extend(formats_in(
                    &std::fs::read_to_string(path).unwrap_or_default(),
                ));
            }
        }
        let pinned = FORMATS.map(|(format, _)| format.to_string());
        assert_eq!(used, BTreeSet::from(pinned));
    }

    /// JSON ends in `Z`, `to_rfc3339` in `+00:00`, and `{}` prints a space and ` UTC`.
    /// Fractions have 0, 3, 6 or 9 digits.
    #[test]
    fn stored_dates_stay_as_they_are() {
        for (nanos, json) in [
            (0, "2026-01-02T03:04:05Z"),
            (500_000_000, "2026-01-02T03:04:05.500Z"),
            (678_901_000, "2026-01-02T03:04:05.678901Z"),
            (678_901_234, "2026-01-02T03:04:05.678901234Z"),
        ] {
            let date = moment(nanos);
            assert_eq!(serde_json::json!(date), json);
            assert_eq!(date.to_rfc3339(), json.replace('Z', "+00:00"));
            let printed = json.replace('T', " ").replace('Z', " UTC");
            assert_eq!(date.to_string(), printed);
            let seconds = date.to_rfc3339_opts(SecondsFormat::Secs, true);
            assert_eq!(seconds, "2026-01-02T03:04:05Z");
            for text in [json, &date.to_rfc3339()] {
                assert_eq!(read(text), Some(date), "{text}");
                let parsed: DateTime<Utc> = serde_json::from_value(text.into()).expect("JSON");
                assert_eq!(parsed, date, "{text}");
            }
        }
    }

    #[test]
    fn dates_are_read_as_before() {
        for text in [
            "2026-01-02T05:04:05+02:00",
            "2026-01-01T19:04:05-08:00",
            "2026-01-02t03:04:05z",
            "2026-01-02 03:04:05Z",
        ] {
            assert_eq!(read(text), Some(moment(0)), "{text}");
        }
        for text in [
            "",
            "now",
            "2026-01-02",
            "2026-01-02T03:04:05",
            "2026-01-02T03:04Z",
            "2026-02-30T03:04:05Z",
            "2026-01-02T24:00:00Z",
            " 2026-01-02T03:04:05Z",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
        assert!(read("2016-12-31T23:59:60Z").is_some(), "a leap second");
        // The roadmap and the grants of the PR limit
        let day = NaiveDate::parse_from_str("2026-01-02", "%Y-%m-%d").expect("day");
        assert_eq!(day, moment(0).date_naive());
        for (text, format) in [
            ("2026-01-02T03:04:05", "%Y-%m-%dT%H:%M:%S"),
            ("2026-01-02T03:04", "%Y-%m-%dT%H:%M"),
        ] {
            let time = NaiveDateTime::parse_from_str(text, format).expect("time");
            assert_eq!(time.format(format).to_string(), text);
        }
    }
}
