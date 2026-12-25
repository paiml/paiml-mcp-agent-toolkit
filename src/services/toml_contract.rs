#![cfg_attr(coverage_nightly, coverage(off))]
//! What `pmat harness comply` and `pmat loop comply` share: their report, and reading the keys of their TOML contract.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub rule: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    /// `harness` or `loop`: what the rules are about.
    #[serde(skip)]
    pub subject: &'static str,
    pub dir: String,
    pub violations: Vec<Finding>,
    pub not_measured: Vec<Finding>,
}

impl Report {
    #[must_use]
    pub fn ok(&self) -> bool {
        self.violations.is_empty() && self.not_measured.is_empty()
    }

    #[must_use]
    pub fn render_text(&self) -> String {
        self.render_text_with(crate::cli::colors::colors_enabled())
    }

    /// With colour off no colour codes are written and the layout stays the same.
    fn render_text_with(&self, colour: bool) -> String {
        use crate::cli::colors;
        let label = |styled: fn(&str) -> String, text: &str| {
            if colour {
                styled(text)
            } else {
                text.to_string()
            }
        };
        let subject = self.subject;
        let mut out = format!("{subject} comply: {}\n", self.dir);
        let parts = [
            (&self.violations, label(colors::fail, "FAIL")),
            (&self.not_measured, label(colors::skip, "NOT_MEASURED")),
        ];
        for (findings, label) in parts {
            for Finding { rule, message } in findings {
                out.push_str(&format!("  {label} {rule}: {message}\n"));
            }
        }
        if self.ok() {
            let pass = label(colors::pass, "PASS");
            out.push_str(&format!("  {pass}: all selected {subject} rules satisfied\n"));
        }
        out
    }
}

/// The rule of `all` whose id is `raw`, in any case.
pub(crate) fn rule_by_id<R: Copy>(
    subject: &str,
    all: &[R],
    id: fn(R) -> &'static str,
    raw: &str,
) -> anyhow::Result<R> {
    let wanted = raw.trim();
    all.iter()
        .copied()
        .find(|&rule| id(rule).eq_ignore_ascii_case(wanted))
        .ok_or_else(|| anyhow::anyhow!("unknown {subject} comply rule id: `{raw}`"))
}

pub(crate) fn req_str(tbl: &toml::Table, key: &str) -> Result<String, String> {
    let val = tbl.get(key).and_then(toml::Value::as_str).map(str::trim);
    match val {
        Some(val) if !val.is_empty() => Ok(val.to_string()),
        _ => Err(format!("missing or empty required field `{key}`")),
    }
}

/// A whole number above 0.
pub(crate) fn req_positive(tbl: &toml::Table, key: &str) -> Result<u64, String> {
    let n = tbl
        .get(key)
        .and_then(toml::Value::as_integer)
        .ok_or_else(|| format!("missing integer field `{key}`"))?;
    u64::try_from(n)
        .ok()
        .filter(|&n| n > 0)
        .ok_or_else(|| format!("field `{key}` must be > 0"))
}

/// The strings of an array; empty where the key is missing.
pub(crate) fn strings<C: FromIterator<String>>(tbl: &toml::Table, key: &str) -> C {
    let items = tbl.get(key).and_then(toml::Value::as_array);
    items
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(violations: &[&str], not_measured: &[&str]) -> Report {
        let findings = |rules: &[&str]| {
            let finding = |rule: &&str| Finding {
                rule: rule.to_string(),
                message: "m".to_string(),
            };
            rules.iter().map(finding).collect()
        };
        Report {
            subject: "loop",
            dir: "d".to_string(),
            violations: findings(violations),
            not_measured: findings(not_measured),
        }
    }

    #[test]
    fn the_report_names_each_finding_and_passes_without_any() {
        for (report, text) in [
            (report(&["LC01"], &[]), "  FAIL LC01: m\n"),
            (report(&[], &["LC02"]), "  NOT_MEASURED LC02: m\n"),
            (report(&[], &[]), "  PASS: all selected loop rules satisfied\n"),
        ] {
            assert_eq!(report.render_text_with(false), format!("loop comply: d\n{text}"));
        }
    }

    #[test]
    fn the_subject_stays_out_of_the_json() {
        let json = serde_json::to_string(&report(&[], &[])).expect("json");
        assert_eq!(json, r#"{"dir":"d","violations":[],"not_measured":[]}"#);
    }

    #[test]
    fn a_key_that_is_missing_empty_or_not_positive_is_an_error() {
        let tbl: toml::Table = toml::from_str("a = ' x '\nb = ''\nn = 5\nz = 0\nl = ['p', 1, 'q']")
            .expect("toml");
        assert_eq!(req_str(&tbl, "a"), Ok("x".to_string()));
        assert!(req_str(&tbl, "b").is_err() && req_str(&tbl, "n").is_err());
        assert_eq!(req_positive(&tbl, "n"), Ok(5));
        assert!(req_positive(&tbl, "z").is_err() && req_positive(&tbl, "a").is_err());
        assert_eq!(strings::<Vec<_>>(&tbl, "l"), ["p", "q"]);
        assert!(strings::<Vec<_>>(&tbl, "none").is_empty());
    }
}
