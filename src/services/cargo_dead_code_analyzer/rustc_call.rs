//! The exact call of rustc with which cargo compiles one target of a package.
//!
//! `cargo rustc -vv` prints the call with its environment. An option that rustc does not know
//! makes rustc stop at once, so cargo builds the dependencies and nothing else.

use regex::Regex;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;
use std::sync::LazyLock;

/// No option of rustc. It also marks the line that belongs to the target.
const STOP: &str = "--pmat-capture";

/// The features that cargo is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Features {
    Default,
    All,
    None,
}

impl Features {
    pub(super) const EVERY: [Self; 3] = [Self::Default, Self::All, Self::None];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Default => "default features",
            Self::All => "all features",
            Self::None => "no features",
        }
    }

    fn argument(self) -> Option<&'static str> {
        match self {
            Self::Default => None,
            Self::All => Some("--all-features"),
            Self::None => Some("--no-default-features"),
        }
    }

    /// The command that says whether the package compiles with these features.
    pub(super) fn cargo_check(self, target_dir: &Path) -> Command {
        let mut cargo = Command::new("cargo");
        cargo.args(["check", "--quiet"]);
        cargo.args(self.argument());
        cargo.arg("--target-dir").arg(target_dir);
        cargo
    }
}

/// A call that can be repeated with another root file.
#[derive(Debug, Clone)]
pub(super) struct RustcCall {
    env: Vec<(String, String)>,
    program: String,
    /// Without the root file and without everything that says what to write where.
    arguments: Vec<String>,
}

impl RustcCall {
    /// The command that makes cargo print the call for the library, or for one program.
    pub(super) fn capture(target: &Value, features: Features, target_dir: &Path) -> Command {
        let mut cargo = Command::new("cargo");
        cargo.args(["rustc", "-vv", "--color", "never", "--profile", "test"]);
        // The profile `test` brings the packages that examples and tests need.
        match target["kind"][0].as_str() {
            Some("bin") => cargo.arg("--bin").args(target["name"].as_str()),
            _ => cargo.arg("--lib"),
        };
        cargo.args(features.argument());
        cargo.arg("--target-dir").arg(target_dir);
        cargo.args(["--", STOP]);
        cargo
    }

    /// The call in the messages of cargo, or what stopped cargo before it.
    pub(super) fn parse(messages: &str) -> Result<Self, String> {
        // The description of a package is in the environment, and it may have several lines.
        let call = messages.split_once(STOP).and_then(|(before, after)| {
            let (_, start) = before.rsplit_once("Running `")?;
            let (end, _) = after.split_once("`\n")?;
            Some(format!("{start}{STOP}{end}"))
        });
        let Some(call) = call else {
            let error = messages
                .lines()
                .find(|l| l.trim_start().starts_with("error"));
            return Err(error
                .unwrap_or("cargo printed no call of rustc")
                .trim()
                .to_string());
        };
        let mut words = split_words(&call).into_iter().peekable();
        let mut env = Vec::new();
        while let Some((name, value)) = words.peek().and_then(|w| w.split_once('=')) {
            env.push((name.to_string(), value.to_string()));
            words.next();
        }
        let program = words.next().ok_or("cargo printed an empty call")?;
        Ok(Self {
            env,
            program,
            arguments: without_output_options(words),
        })
    }

    pub(super) fn has_features(&self, required: &Value) -> bool {
        let enabled = self.cfgs();
        let mut required = required.as_array().into_iter().flatten();
        required.all(|f| enabled.contains(&format!("feature={f}")))
    }

    /// What `--cfg` sets, as `name` or `name="value"`.
    pub(super) fn cfgs(&self) -> BTreeSet<String> {
        let pairs = self.arguments.windows(2);
        pairs
            .filter(|pair| pair[0] == "--cfg")
            .map(|pair| pair[1].clone())
            .collect()
    }

    /// The command that prints what the target platform sets.
    pub(super) fn platform_cfgs(&self) -> Command {
        let mut rustc = Command::new(&self.program);
        rustc
            .envs(self.env.iter().cloned())
            .args(["--print", "cfg"]);
        for pair in self.arguments.windows(2).filter(|p| p[0] == "--target") {
            rustc.args(pair);
        }
        rustc
    }

    /// The command that checks another root file and reports dead code, whatever the sources
    /// allow. It writes only into `out`.
    pub(super) fn check(&self, root: &Path, out: &Path, kind: CrateKind) -> Command {
        let mut rustc = Command::new(&self.program);
        rustc.envs(self.env.iter().cloned());
        // Cargo sets these for tests and benches only.
        rustc.env("CARGO_TARGET_TMPDIR", out);
        rustc.args(&self.arguments).arg(root);
        rustc.args(match kind {
            CrateKind::Program => &["--crate-type", "bin"][..],
            CrateKind::Library => &["--crate-type", "lib"],
            CrateKind::Tests => &["--test"],
        });
        rustc.arg("--out-dir").arg(out);
        rustc.args(["--emit=metadata,dep-info", "--error-format=json"]);
        rustc.args(["--cap-lints", "allow"]);
        rustc.args(["--force-warn", "dead_code"]);
        rustc.args(["--force-warn", "unreachable_code"]);
        rustc
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CrateKind {
    Program,
    Library,
    Tests,
}

/// Drop the root file and the options that decide what rustc writes and prints.
fn without_output_options(mut words: impl Iterator<Item = String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    while let Some(word) = words.next() {
        let value = HAVE_VALUE.contains(&word.as_str()).then(|| words.next());
        let value = value.flatten();
        if !is_about_output(&word, value.as_deref().unwrap_or_default()) {
            kept.push(word);
            kept.extend(value);
        }
    }
    kept
}

/// The options, among those that matter here, whose value is the next word.
const HAVE_VALUE: [&str; 6] = [
    "-C",
    "--crate-type",
    "--out-dir",
    "--emit",
    "--json",
    "--error-format",
];

fn is_about_output(word: &str, value: &str) -> bool {
    let starts = |text: &str, with: &[&str]| with.iter().any(|w| text.starts_with(w));
    if word == "-C" {
        return starts(value, &["incremental", "extra-filename"]);
    }
    let options = [
        "--emit",
        "--json",
        "--error-format",
        "--crate-type",
        "--out-dir",
    ];
    let is_root = word.ends_with(".rs") && !word.starts_with('-');
    is_root || starts(word, &options) || [STOP, "--test"].contains(&word)
}

/// `'…'`, `\x`, spaces, or plain text: cargo quotes in no other way.
static PIECE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)'([^']*)'|\\(.)| +|([^ '\\]+)").expect("a valid pattern"));

/// Split a line as a shell does.
fn split_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    for piece in PIECE.captures_iter(line) {
        if piece[0].starts_with(' ') {
            words.extend(word.take());
            continue;
        }
        let text = piece.iter().skip(1).flatten().map(|m| m.as_str());
        word.get_or_insert_default().extend(text);
    }
    words.extend(word);
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = "     Running `A='' B='it'\\''s\n\"x\"' /bin/rustc --crate-name a \
        --edition=2021 src/lib.rs --error-format=json --emit=dep-info,link -C opt-level=0 --test \
        --cfg 'feature=\"extra\"' -C incremental=/t --out-dir /t --pmat-capture`\n";

    #[test]
    fn the_call_keeps_what_decides_the_meaning_of_the_code() {
        let call = RustcCall::parse(LINE).expect("a call");
        let variable = |name: &str, value: &str| (name.to_string(), value.to_string());
        assert_eq!(call.env, [variable("A", ""), variable("B", "it's\n\"x\"")]);
        assert_eq!(call.program, "/bin/rustc");
        let kept = "--crate-name a --edition=2021 -C opt-level=0 --cfg feature=\"extra\"";
        assert_eq!(call.arguments.join(" "), kept);
    }

    #[test]
    fn a_target_with_a_missing_feature_is_not_built() {
        let call = RustcCall::parse(LINE).expect("a call");
        assert!(call.has_features(&Value::Null));
        assert!(call.has_features(&serde_json::json!(["extra"])));
        assert!(!call.has_features(&serde_json::json!(["extra", "other"])));
    }

    #[test]
    fn without_a_call_the_error_of_cargo_is_the_reason() {
        let messages = "   Compiling dep v1.0.0\nerror[E0425]: cannot find `x`\n";
        let reason = RustcCall::parse(messages).expect_err("no call");
        assert_eq!(reason, "error[E0425]: cannot find `x`");
    }
}
