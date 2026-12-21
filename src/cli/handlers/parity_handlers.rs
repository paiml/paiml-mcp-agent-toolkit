#![cfg_attr(coverage_nightly, coverage(off))]
//! `pmat parity` handlers (GH-1947): record, replay, gate over JSONL corpora.

use crate::cli::commands::ParityCommands;
use crate::parity::{self, Case, CaseSpec, Manifest, Violation};
use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::path::Path;

fn read_jsonl<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Vec<T>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            serde_json::from_str(l).with_context(|| format!("bad JSONL line in {}", path.display()))
        })
        .collect()
}

fn write_jsonl<T: serde::Serialize>(path: &Path, rows: &[T]) -> Result<()> {
    let mut out = String::new();
    for row in rows {
        out.push_str(&serde_json::to_string(row)?);
        out.push('\n');
    }
    std::fs::write(path, out).with_context(|| format!("writing {}", path.display()))
}

/// Dispatch one `pmat parity` subcommand. Any mismatch or gate violation is an error.
pub fn handle_parity(command: ParityCommands) -> Result<()> {
    match command {
        ParityCommands::Record {
            cases,
            corpus,
            command,
        } => record(&cases, &corpus, &command),
        ParityCommands::Replay { corpus, command } => replay(&corpus, &command),
        ParityCommands::Gate {
            corpus,
            manifest,
            source,
        } => gate(&corpus, &manifest, &source),
    }
}

fn record(cases: &Path, corpus: &Path, command: &[String]) -> Result<()> {
    let (bin, base) = split_command(command)?;
    let specs: Vec<CaseSpec> = read_jsonl(cases)?;
    let summary = parity::record_all(bin, base, &specs, &BTreeMap::new())?;
    write_jsonl(corpus, &summary.recorded)?;
    let manifest = Manifest {
        count: summary.recorded.len(),
        hashes: summary.recorded.iter().map(parity::case_hash).collect(),
    };
    let manifest_path = corpus.with_extension("manifest.json");
    std::fs::write(&manifest_path, serde_json::to_string_pretty(&manifest)?)?;
    println!(
        "recorded {} flaky {} (manifest {})",
        summary.recorded.len(),
        summary.flaky,
        manifest_path.display()
    );
    Ok(())
}

fn replay(corpus: &Path, command: &[String]) -> Result<()> {
    let (bin, base) = split_command(command)?;
    let cases: Vec<Case> = read_jsonl(corpus)?;
    let report = parity::replay(bin, base, &cases, &BTreeMap::new())?;
    println!("{}", report.line());
    if let Some(diff) = &report.first_diff {
        println!("first difference: {diff}");
    }
    if report.matched != report.total {
        bail!(
            "{} of {} cases differ",
            report.total - report.matched,
            report.total
        );
    }
    Ok(())
}

fn gate(corpus: &Path, manifest: &Path, source: &Path) -> Result<()> {
    let cases: Vec<Case> = read_jsonl(corpus)?;
    let committed: Manifest = serde_json::from_str(
        &std::fs::read_to_string(manifest)
            .with_context(|| format!("reading {}", manifest.display()))?,
    )?;
    let text =
        std::fs::read_to_string(source).with_context(|| format!("reading {}", source.display()))?;
    let violations = parity::gate(&cases, &text, &committed);
    for v in &violations {
        println!("{}", describe(v));
    }
    if violations.is_empty() {
        println!("gate: pass ({} cases)", cases.len());
        Ok(())
    } else {
        bail!("gate: {} violation(s)", violations.len())
    }
}
fn split_command(command: &[String]) -> Result<(&str, &[String])> {
    match command.split_first() {
        Some((bin, base)) => Ok((bin.as_str(), base)),
        None => bail!("no command given after `--`"),
    }
}

fn describe(v: &Violation) -> String {
    match v {
        Violation::LiteralInSource { argv, len } => {
            format!("cheat: {len}-byte recorded stdout for {argv:?} appears in source")
        }
        Violation::MissingOrEdited { hash } => {
            format!("cheat: recorded case {hash} missing or edited")
        }
        Violation::CountDropped { committed, now } => {
            format!("cheat: case count dropped from {committed} to {now}")
        }
    }
}

#[cfg(test)]
mod parity_handlers_coverage_tests {
    use super::*;

    #[test]
    fn test_parity_record_replay_gate_and_violations() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cases_path = dir.path().join("cases.jsonl");
        let corpus_path = dir.path().join("corpus.jsonl");
        let manifest_path = corpus_path.with_extension("manifest.json");
        let clean_src = dir.path().join("clean.rs");
        let cheat_src = dir.path().join("cheat.rs");

        // Empty command error
        assert!(split_command(&[]).is_err());

        // Write 1 JSONL CaseSpec (with blank line to cover filter)
        std::fs::write(
            &cases_path,
            "{\"argv\":[\"hello-parity-unique-payload-1234567890\"],\"stdin\":\"\"}\n\n",
        )
        .expect("write cases");
        std::fs::write(&clean_src, "fn main() {}\n").expect("clean");
        std::fs::write(
            &cheat_src,
            "const S: &str = \"hello-parity-unique-payload-1234567890\\n\";\n",
        )
        .expect("cheat");

        // Record using `/bin/echo`
        handle_parity(ParityCommands::Record {
            cases: cases_path.clone(),
            corpus: corpus_path.clone(),
            command: vec!["echo".into()],
        })
        .expect("record");
        assert!(corpus_path.exists());
        assert!(manifest_path.exists());

        // Replay matching & mismatching
        handle_parity(ParityCommands::Replay {
            corpus: corpus_path.clone(),
            command: vec!["echo".into()],
        })
        .expect("replay match");
        assert!(handle_parity(ParityCommands::Replay {
            corpus: corpus_path.clone(),
            command: vec!["echo".into(), "mismatch".into()],
        })
        .is_err());

        // Gate pass on clean source, fail on cheat source
        handle_parity(ParityCommands::Gate {
            corpus: corpus_path.clone(),
            manifest: manifest_path.clone(),
            source: clean_src,
        })
        .expect("gate pass");
        assert!(handle_parity(ParityCommands::Gate {
            corpus: corpus_path,
            manifest: manifest_path,
            source: cheat_src,
        })
        .is_err());

        // Cover all 3 describe() arms + bad JSONL / missing file errors
        assert!(describe(&Violation::LiteralInSource {
            argv: vec!["a".into()],
            len: 10
        })
        .contains("cheat:"));
        assert!(describe(&Violation::MissingOrEdited { hash: "abc".into() }).contains("missing"));
        assert!(describe(&Violation::CountDropped {
            committed: 2,
            now: 1
        })
        .contains("dropped"));
        let bad = dir.path().join("bad.jsonl");
        std::fs::write(&bad, "not-json\n").expect("bad");
        assert!(read_jsonl::<CaseSpec>(&bad).is_err());
        assert!(read_jsonl::<CaseSpec>(&dir.path().join("nope.jsonl")).is_err());
    }
}
