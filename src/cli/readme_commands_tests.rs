//! What README.md tells a reader to type must work, and its MCP tool counts must be real.
//!
//! The README showed `pmat prompt --list`, `pmat repo-score .`, `pmat query --docs`,
//! `pmat analyze tdg --min-grade B` and `pmat mutate`. The released binary refused every
//! one of them, and nothing read the README, so nothing noticed. These tests hand each
//! shown command to the parser the binary uses.

use crate::cli::commands::{on_big_stack, Mode};
use crate::cli::Cli;
use clap::Parser;

/// Fence labels whose content a reader would type or paste.
const COMMAND_FENCES: &[&str] = &["console", "bash", "sh", "shell", "yaml"];

/// One `pmat …` command, with the 1-based README line it starts on.
#[derive(Debug, PartialEq, Eq)]
struct Shown {
    line: usize,
    argv: Vec<String>,
}

fn readme() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("README.md");
    std::fs::read_to_string(&path).expect("README.md is in the repository and in the package")
}

/// Every `pmat` command inside a command fence. A trailing `\` joins the next line.
fn shown_commands(markdown: &str) -> Vec<Shown> {
    let mut found = Vec::new();
    let mut fence: Option<&str> = None;
    let mut pending: Option<(usize, String)> = None;
    for (index, raw) in markdown.lines().enumerate() {
        if let Some(label) = raw.trim_start().strip_prefix("```") {
            fence = if fence.is_some() {
                None
            } else {
                Some(label.trim())
            };
            pending = None;
            continue;
        }
        if !fence.is_some_and(|label| COMMAND_FENCES.contains(&label)) {
            continue;
        }
        let (line, mut text) = pending.take().unwrap_or((index + 1, String::new()));
        if let Some(head) = raw.strip_suffix('\\') {
            text.push_str(head);
            text.push(' ');
            pending = Some((line, text));
            continue;
        }
        text.push_str(raw);
        found.extend(
            simple_commands(&text)
                .iter()
                .filter_map(|words| pmat_argv(words))
                .map(|argv| Shown { line, argv }),
        );
    }
    found
}

/// Split one shell line into simple commands. Knows the quotes, comments, operators and
/// redirections a README uses, and nothing more.
fn simple_commands(line: &str) -> Vec<Vec<String>> {
    let mut split = ShellLine::default();
    for c in line.chars() {
        if c == '#' && split.quote.is_none() && split.word.is_none() {
            break; // the rest is a comment
        }
        split.take(c);
    }
    split.end_command();
    split.commands
}

/// What [`simple_commands`] has read so far.
#[derive(Default)]
struct ShellLine {
    commands: Vec<Vec<String>>,
    command: Vec<String>,
    word: Option<String>,
    quote: Option<char>,
}

impl ShellLine {
    fn take(&mut self, c: char) {
        match (self.quote, c) {
            (Some(open), _) if c == open => self.quote = None,
            (Some(_), _) => self.push(c),
            (None, '\'' | '"') => {
                self.quote = Some(c);
                self.word.get_or_insert_with(String::new);
            }
            (None, '|' | '&' | ';' | '(' | ')' | '<' | '>') => self.operator(c),
            (None, _) if c.is_whitespace() => self.end_word(),
            (None, _) => self.push(c),
        }
    }

    fn push(&mut self, c: char) {
        self.word.get_or_insert_with(String::new).push(c);
    }

    fn operator(&mut self, c: char) {
        // The `2` of `2>` names a stream; it is not an argument.
        let digits = |w: &str| w.chars().all(|d| d.is_ascii_digit());
        if c == '>' && self.word.as_deref().is_some_and(digits) {
            self.word = None;
        }
        self.end_command();
    }

    fn end_word(&mut self) {
        self.command.extend(self.word.take());
    }

    fn end_command(&mut self) {
        self.end_word();
        if !self.command.is_empty() {
            self.commands.push(std::mem::take(&mut self.command));
        }
    }
}

/// The argv of a `pmat` command, past what may stand before it: `NAME=value`
/// assignments, `time`, and the `- run:` of a workflow step.
fn pmat_argv(words: &[String]) -> Option<Vec<String>> {
    let start = words
        .iter()
        .position(|w| !(w.contains('=') || matches!(w.as_str(), "time" | "-" | "run:")))?;
    (words[start] == "pmat").then(|| words[start..].to_vec())
}

/// Why the binary refuses `argv`, or `None` when it accepts it.
fn refusal(argv: &[String]) -> Option<String> {
    if argv.len() == 1 || matches!(crate::cli::forced_mode_from_args(argv), Some(Mode::Mcp)) {
        return None; // starts the MCP server; no subcommand is parsed
    }
    let owned = argv.to_vec();
    on_big_stack(move || Cli::try_parse_from(&owned).err().map(|e| e.to_string()))
        .map(|e| e.lines().next().unwrap_or_default().to_string())
}

fn refused(markdown: &str) -> Vec<String> {
    shown_commands(markdown)
        .iter()
        .filter_map(|shown| {
            refusal(&shown.argv)
                .map(|why| format!("line {}: `{}`: {why}", shown.line, shown.argv.join(" ")))
        })
        .collect()
}

/// Every number the text puts next to the word "tools".
fn stated_tool_counts(markdown: &str) -> Vec<(usize, usize)> {
    let count = regex::Regex::new(
        r"(\d+)\*{0,2} (?:MCP )?tools\b|tools: (\d+)|MCP Tools \| (\d+)|^# (\d+)$",
    )
    .expect("static regex must compile");
    markdown
        .lines()
        .enumerate()
        .flat_map(|(index, line)| {
            count
                .captures_iter(line)
                .filter_map(|c| c.iter().skip(1).flatten().next()?.as_str().parse().ok())
                .map(|stated| (index + 1, stated))
                .collect::<Vec<(usize, usize)>>()
        })
        .collect()
}

#[test]
fn every_pmat_command_in_the_readme_is_accepted() {
    let text = readme();
    let shown = shown_commands(&text).len();
    assert!(shown >= 30, "read only {shown} commands from README.md");
    let refused = refused(&text);
    assert!(
        refused.is_empty(),
        "README.md shows {} command(s) this build refuses:\n{}",
        refused.len(),
        refused.join("\n")
    );
}

#[test]
fn commands_the_readme_used_to_show_are_refused() {
    let old = [
        "pmat prompt --list",
        "pmat prompt code-coverage",
        "pmat repo-score .",
        "pmat query \"authentication\" --docs",
        "pmat analyze tdg --fail-on-violation --min-grade B",
        "pmat tdg check-regression",
    ];
    for command in old {
        let fenced = format!("```console\n{command}   # as it was\n```\n");
        assert_eq!(refused(&fenced).len(), 1, "{command} must be refused");
    }
}

#[test]
fn every_mcp_tool_count_and_name_in_the_readme_is_real() {
    let text = readme();
    let tools = crate::mcp_pmcp::tool_manifest::canonical_tool_names();
    let stated = stated_tool_counts(&text);
    assert!(stated.len() >= 4, "found only {stated:?}");
    let wrong: Vec<_> = stated.iter().filter(|(_, n)| *n != tools.len()).collect();
    assert!(
        wrong.is_empty(),
        "the server offers {} tools; README.md says otherwise at (line, count): {wrong:?}",
        tools.len()
    );
    let missing: Vec<_> = tools
        .iter()
        .filter(|name| !text.contains(&format!("`{name}`")))
        .collect();
    assert!(missing.is_empty(), "README.md does not list {missing:?}");
}

#[test]
fn a_shell_line_splits_into_its_commands() {
    let words = |line: &str| {
        simple_commands(line)
            .into_iter()
            .map(|c| c.join("|"))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        words("pmat query \"a b # c\" -G  # why"),
        ["pmat|query|a b # c|-G"]
    );
    assert_eq!(
        words("printf '%s' '{\"a\":1}' | pmat --mode mcp 2>/dev/null | jq -r '.x | length'"),
        [
            "printf|%s|{\"a\":1}",
            "pmat|--mode|mcp",
            "/dev/null",
            "jq|-r|.x | length"
        ]
    );
    assert_eq!(words("a && b; c &"), ["a", "b", "c"]);
    assert_eq!(words("# only a comment"), Vec::<String>::new());
}

#[test]
fn commands_are_found_in_command_fences_only() {
    let markdown = "`pmat inline`\n```text\npmat text\n```\n```console\npmat tdg \\\n  --path src\n\
                    X=1 pmat context\nclaude mcp add pmat\n```\n```yaml\n  - run: pmat verify\n```\n";
    let found: Vec<_> = shown_commands(markdown)
        .into_iter()
        .map(|s| (s.line, s.argv.join(" ")))
        .collect();
    let expected = [
        (6, "pmat tdg --path src"),
        (8, "pmat context"),
        (12, "pmat verify"),
    ];
    assert_eq!(found, expected.map(|(n, c)| (n, c.to_string())));
}

#[test]
fn tool_counts_are_read_in_every_shape_the_readme_uses() {
    let text = "- 20 tools for x\nserves **all 21 tools, not\n#     tools: 7\n| MCP Tools | 9 available |\n# 5\n";
    assert_eq!(
        stated_tool_counts(text),
        [(1, 20), (2, 21), (3, 7), (4, 9), (5, 5)]
    );
}
