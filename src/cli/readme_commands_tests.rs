//! What README.md tells a reader to type must work, and its MCP tool counts and names must
//! be real.
//!
//! The README showed `pmat prompt --list`, `pmat repo-score .`, `pmat query --docs`,
//! `pmat analyze tdg --min-grade B` and `pmat mutate`. The released binary refused every
//! one of them, and nothing read the README, so nothing noticed. These tests hand each
//! shown command to the parser the binary uses. A command stands in a fence or in a code
//! span. `pmat` anywhere else, or in a form they cannot read, fails too: a skipped command
//! would look like a checked one. Only comments in a fence are left alone; they hold output.

use crate::cli::commands::{on_big_stack, Mode};
use crate::cli::Cli;
use crate::mcp_pmcp::tool_manifest::LIVE_MCP_TOOLS;
use clap::error::ErrorKind;
use clap::Parser;
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

/// Fence labels whose content a reader would type or paste into a shell.
const COMMAND_FENCES: &[&str] = &["console", "bash", "sh", "shell", "yaml"];

/// What may stand before a program: a prompt, a wrapper, the `- run:` of a workflow step.
const PREFIXES: &[&str] = &["$", "env", "sudo", "time", "-", "run:"];

/// Commands that take `pmat` as a name. What they run, if anything, follows a `--`.
const TAKE_A_NAME: &[&str] = &["cargo install ", "claude mcp add "];

/// The program's name as a word, not as a part of `.pmat/` or `pmat-book`.
static NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[^\w.-])pmat(?:$|[^\w./-])").expect("static regex must compile")
});

/// A web address, up to what ends it in Markdown or HTML.
static ADDRESS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"https?://[^\s)>"]+"#).expect("static regex must compile"));

/// One `pmat …` command, with the 1-based README line it is on.
#[derive(Debug)]
struct Shown {
    line: usize,
    argv: Vec<String>,
    /// Named in running text ("`pmat comply` runs …"), which may leave its arguments out.
    mention: bool,
}

/// What the README says about running `pmat`.
#[derive(Default)]
struct Reading {
    shown: Vec<Shown>,
    /// Text that names `pmat` in a form this file cannot read.
    unread: Vec<String>,
}

/// A fenced block: the backticks or tildes that open it, its label, the line its text
/// starts on, and that text.
struct Fence<'a> {
    marker: &'a str,
    label: &'a str,
    line: usize,
    text: String,
}

impl Reading {
    fn of(markdown: &str) -> Self {
        let mut reading = Self::default();
        let mut open: Option<Fence> = None;
        for (index, text) in markdown.lines().enumerate() {
            let line = index + 1;
            open = match (open.take(), fence_marker(text)) {
                (Some(fence), Some((marker, ""))) if marker.starts_with(fence.marker) => {
                    reading.fence(&fence);
                    None
                }
                (Some(mut fence), _) => {
                    fence.text.push_str(text);
                    fence.text.push('\n');
                    Some(fence)
                }
                (None, Some((marker, info))) => Some(Fence {
                    marker,
                    label: info.split_whitespace().next().unwrap_or_default(),
                    line: line + 1,
                    text: String::new(),
                }),
                (None, None) => {
                    reading.prose(line, text);
                    None
                }
            };
        }
        // A fence that is never closed runs to the end of the file.
        if let Some(fence) = open {
            reading.fence(&fence);
        }
        reading
    }

    fn fence(&mut self, fence: &Fence) {
        let json = (fence.label == "json").then(|| serde_json::from_str(&fence.text));
        if COMMAND_FENCES.contains(&fence.label) {
            self.shell(fence.line, &fence.text, false);
        } else if let Some(Ok(config)) = json {
            self.config(fence.line, &config);
        } else if names_pmat(&fence.text) {
            let (line, label) = (fence.line - 1, fence.label);
            self.unread
                .push(format!("line {line}: a fence labelled {label:?}"));
        }
    }

    /// One line of running text. Its commands stand in code spans.
    fn prose(&mut self, line: usize, text: &str) {
        let text = if text.contains('&') {
            text.to_string() // `&quot;` is no shell text: what is in `<code>` stays outside
        } else {
            text.replace("<code>", "`").replace("</code>", "`")
        };
        let parts: Vec<&str> = text.split('`').collect();
        let outside = if parts.len().is_multiple_of(2) {
            text.clone() // a span goes on in another line, so no part of this one is safe
        } else {
            let outside: Vec<&str> = parts.iter().step_by(2).copied().collect();
            outside.join(" ")
        };
        if names_pmat(&ADDRESS.replace_all(&outside, "")) {
            self.unread
                .push(format!("line {line}: outside a code span: {text}"));
        }
        for span in parts.iter().skip(1).step_by(2) {
            self.shell(line, span, true);
        }
    }

    fn shell(&mut self, line: usize, text: &str, mention: bool) {
        let shell = Shell::read(line, text);
        if shell.quote.is_some() && names_pmat(text) {
            self.unread
                .push(format!("line {line}: a quote below is never closed"));
        }
        for (line, words) in shell.commands {
            self.command(line, &words, mention);
        }
    }

    /// An MCP client's configuration: `"command": "pmat", "args": ["--mode", "mcp"]` runs
    /// `pmat --mode mcp`. A text in any other field counts as a command of its own.
    fn config(&mut self, line: usize, value: &Value) {
        let Value::Object(fields) = value else {
            return self.command(line, &texts(value), false);
        };
        let program = ["command", "args"].map(|key| fields.get(key).map(texts));
        self.command(
            line,
            &program.into_iter().flatten().flatten().collect::<Vec<_>>(),
            false,
        );
        for (key, field) in fields {
            if key != "command" && key != "args" {
                self.config(line, field);
            }
        }
    }

    /// One simple command, as its words.
    fn command(&mut self, line: usize, words: &[String], mention: bool) {
        let mut command = past_prefixes(words);
        let mut naming = words;
        if TAKE_A_NAME.iter().any(|c| command.join(" ").starts_with(c)) {
            let dashes = command.iter().position(|w| w == "--");
            command = &command[dashes.map_or(command.len(), |at| at + 1)..];
            naming = command;
        }
        let runs_pmat = command.first().is_some_and(|program| is_pmat(program));
        let unread = !runs_pmat && names_pmat(&naming.join(" "));
        if unread || words.iter().any(|w| hides_pmat(w)) {
            self.unread
                .push(format!("line {line}: {}", words.join(" ")));
        } else if runs_pmat {
            let mut argv = command.to_vec();
            argv[0] = "pmat".to_string();
            self.shown.push(Shown {
                line,
                argv,
                mention,
            });
        }
    }

    fn refused(&self) -> Vec<String> {
        self.shown
            .iter()
            .filter_map(|shown| {
                refusal(shown)
                    .map(|why| format!("line {}: `{}`: {why}", shown.line, shown.argv.join(" ")))
            })
            .collect()
    }
}

/// The `pmat` commands in the code spans of a message that this build refuses, with the reason.
/// A message that recommends such a command helps nobody.
pub(crate) fn refused_commands(message: &str) -> Vec<String> {
    let reading = Reading::of(message);
    assert!(!reading.shown.is_empty(), "no command in: {message}");
    reading.refused()
}

/// The three or more backticks or tildes that open or close a fence, and what follows them.
fn fence_marker(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_start();
    let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let info = line.trim_start_matches(mark);
    let marker = &line[..line.len() - info.len()];
    // With more backticks after them, three backticks open a span in this line.
    let span = mark == '`' && info.contains('`');
    (marker.len() >= 3 && !span).then(|| (marker, info.trim()))
}

fn names_pmat(text: &str) -> bool {
    NAME.is_match(text)
}

fn is_pmat(program: &str) -> bool {
    program.rsplit('/').next() == Some("pmat")
}

/// Whether a quoted word runs a `pmat` command of its own.
fn hides_pmat(word: &str) -> bool {
    (word.contains("$(") || word.contains('`')) && names_pmat(word)
}

/// Every text in a JSON value, in order.
fn texts(value: &Value) -> Vec<String> {
    match value {
        Value::String(text) => vec![text.clone()],
        Value::Array(items) => items.iter().flat_map(texts).collect(),
        Value::Object(fields) => fields.values().flat_map(texts).collect(),
        _ => Vec::new(),
    }
}

/// `words` from the program on, past [`PREFIXES`] and `NAME=value` assignments.
fn past_prefixes(words: &[String]) -> &[String] {
    let before = |w: &String| w.contains('=') || PREFIXES.contains(&w.as_str());
    let start = words.iter().position(|w| !before(w));
    &words[start.unwrap_or(words.len())..]
}

/// Splits shell text into simple commands, each with the line of its first word. Knows the
/// quotes, escapes, comments, operators and redirections a README uses, and nothing more.
#[derive(Default)]
struct Shell {
    line: usize,
    commands: Vec<(usize, Vec<String>)>,
    /// The line the command being read starts on.
    start: usize,
    command: Vec<String>,
    word: Option<String>,
    quote: Option<char>,
    /// The next word is the file of a redirection, not an argument.
    redirected: bool,
}

impl Shell {
    fn read(line: usize, text: &str) -> Self {
        let mut shell = Self {
            line,
            ..Self::default()
        };
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\\' if shell.quote != Some('\'') => match chars.next() {
                    Some('\n') | None => shell.line += 1, // joins two lines
                    Some(escaped) => shell.word().push(escaped),
                },
                '#' if shell.quote.is_none() && shell.word.is_none() => {
                    while chars.next_if(|&c| c != '\n').is_some() {} // a comment
                }
                _ => shell.take(c),
            }
        }
        shell.end_command();
        shell
    }

    fn take(&mut self, c: char) {
        match (self.quote, c) {
            (Some(open), _) if c == open => self.quote = None,
            (Some(_), _) => self.word().push(c),
            (None, '\'' | '"') => {
                self.word();
                self.quote = Some(c);
            }
            (None, '<' | '>') => self.redirect(),
            (None, '&') if self.redirected && self.word.is_none() => {} // `2>&1`
            (None, '\n' | '|' | '&' | ';' | '(' | ')') => self.end_command(),
            (None, _) if c.is_whitespace() => self.end_word(),
            (None, _) => self.word().push(c),
        }
        if c == '\n' {
            self.line += 1;
        }
    }

    /// The word being read, started if there is none.
    fn word(&mut self) -> &mut String {
        if self.command.is_empty() && self.word.is_none() {
            self.start = self.line;
        }
        self.word.get_or_insert_with(String::new)
    }

    fn redirect(&mut self) {
        // The `2` of `2>` names a stream; it is not an argument.
        let stream = |w: &str| w.chars().all(|c| c.is_ascii_digit());
        if self.word.as_deref().is_some_and(stream) {
            self.word = None;
        }
        self.end_word();
        self.redirected = true;
    }

    fn end_word(&mut self) {
        if let Some(word) = self.word.take() {
            // `<<< "$(pmat …)"` runs a command where a file name would stand.
            if !std::mem::take(&mut self.redirected) || hides_pmat(&word) {
                self.command.push(word);
            }
        }
    }

    fn end_command(&mut self) {
        self.end_word();
        self.redirected = false;
        if !self.command.is_empty() {
            let command = std::mem::take(&mut self.command);
            self.commands.push((self.start, command));
        }
    }
}

/// Why the binary refuses a shown command, or `None` when it accepts it.
fn refusal(shown: &Shown) -> Option<String> {
    let (argv, mention) = (shown.argv.clone(), shown.mention);
    if argv.len() == 1 || matches!(crate::cli::forced_mode_from_args(&argv), Some(Mode::Mcp)) {
        return None; // the program's name, or the MCP server: no subcommand is parsed
    }
    on_big_stack(move || {
        let error = Cli::try_parse_from(&argv).err()?;
        let incomplete = matches!(
            error.kind(),
            ErrorKind::MissingRequiredArgument
                | ErrorKind::MissingSubcommand
                | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
        );
        // `--help` and `--version` are errors to clap too, but print to stdout and exit 0.
        let accepted = !error.use_stderr() || (mention && incomplete);
        let text = error.to_string();
        (!accepted).then(|| text.lines().next().unwrap_or_default().to_string())
    })
}

/// Every number the text gives for the MCP tools, in the shapes the README uses.
fn stated_tool_counts(markdown: &str) -> Vec<(usize, usize)> {
    let count = Regex::new(
        r"(\d+)\*{0,2} (?:MCP )?tools\b|tools: (\d+)|MCP Tools \| (\d+)|^# (\d+)$|^The (\d+), in the order",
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

/// The names listed under "The N, in the order of the manifest:". One in parentheses only
/// explains the name before it.
fn listed_tools(markdown: &str) -> Vec<String> {
    let list = markdown
        .lines()
        .skip_while(|l| !l.ends_with(", in the order of the manifest:"))
        .skip(1)
        .take_while(|l| l.is_empty() || l.starts_with("- ") || l.starts_with("  "))
        .collect::<Vec<_>>()
        .join(" ");
    let note = Regex::new(r"\([^)]*\)").expect("static regex must compile");
    let name = Regex::new("`([^`]+)`").expect("static regex must compile");
    name.captures_iter(&note.replace_all(&list, ""))
        .map(|c| c[1].to_string())
        .collect()
}

/// What the text says about the MCP tools that the server's manifest does not.
fn wrong_about_tools(markdown: &str) -> Vec<String> {
    let tools: Vec<&str> = LIVE_MCP_TOOLS.iter().map(|(name, _)| *name).collect();
    let mut wrong: Vec<String> = stated_tool_counts(markdown)
        .into_iter()
        .filter(|(_, stated)| *stated != tools.len())
        .map(|(line, stated)| format!("line {line} says {stated} tools, not {}", tools.len()))
        .collect();
    let listed = listed_tools(markdown);
    if listed != tools {
        wrong.push(format!("the list is {listed:?}, the manifest {tools:?}"));
    }
    wrong
}

#[test]
fn every_pmat_command_in_the_readme_is_accepted() {
    let reading = Reading::of(&readme());
    let refused = reading.refused();
    assert!(
        refused.is_empty() && reading.unread.is_empty(),
        "README.md shows {} command(s) this build refuses:\n{}\n\nand names pmat {} time(s) \
         where this test cannot read it. Put a command in a `console` fence, with its output in \
         comments, or in single backticks:\n{}",
        refused.len(),
        refused.join("\n"),
        reading.unread.len(),
        reading.unread.join("\n")
    );
    let typed = reading.shown.iter().filter(|s| !s.mention).count();
    let mentioned = reading.shown.len() - typed;
    assert!(
        typed >= 50 && mentioned >= 15,
        "read only {typed} commands and {mentioned} mentions from README.md"
    );
}

#[test]
fn commands_the_readme_used_to_show_are_refused() {
    let old = [
        "```console\npmat prompt --list   # as it was\n```",
        "```console\npmat prompt code-coverage\n```",
        "```bash\npmat repo-score .\n```",
        "```console\npmat query \"authentication\" --docs\n```",
        "```console\npmat analyze tdg --fail-on-violation --min-grade B\n```",
        "```console\npmat tdg check-regression\n```",
        // Typed, not mentioned: a build with `mutation-testing` lacks only its `--target`.
        "```console\npmat mutate --threshold 80\n```",
        "with `pmat query --docs`.",
    ];
    for markdown in old {
        let reading = Reading::of(markdown);
        assert_eq!(reading.refused().len(), 1, "{markdown} must be refused");
        assert!(reading.unread.is_empty(), "{:?}", reading.unread);
    }
}

#[test]
fn a_command_is_read_in_whatever_form_it_is_shown() {
    let forms = [
        "```console\n$ pmat prompt --list\n```",
        "```sh\nenv X=1 pmat prompt --list 2>&1 | tee log\n```",
        "```sh\nX=1 sudo ./target/release/pmat prompt > log --list\n```",
        "```bash title\ndiff a <(pmat prompt --list)\n```",
        "```yaml\n  - run: pmat prompt --list\n```",
        "~~~bash\npmat prompt --list\n~~~",
        "````sh\n```\npmat prompt \\\n  --list\n````",
        "```sh\n# a comment does not go on \\\npmat prompt --list\n```",
        "```sh\nclaude mcp add x -- pmat prompt --list\n```",
        "```sh\npmat prompt --list",
        "```json\n{\"x\": {\"command\": \"pmat\", \"args\": [\"prompt\", \"--list\"]}}\n```",
        "Run `pmat prompt --list` for it.",
        "```pmat prompt --list```",
        "<p><em><code>pmat prompt --list</code></em></p>",
    ];
    for markdown in forms {
        let reading = Reading::of(markdown);
        let shown: Vec<_> = reading.shown.iter().map(|s| s.argv.join(" ")).collect();
        assert_eq!(shown, ["pmat prompt --list"], "{markdown}");
        assert_eq!(reading.refused().len(), 1, "{markdown}");
        assert!(reading.unread.is_empty(), "{:?}", reading.unread);
    }
}

#[test]
fn a_command_that_cannot_be_read_is_reported() {
    let forms = [
        "```sh\nif pmat prompt --list; then :; fi\n```",
        "```sh\necho \"$(pmat prompt --list)\"\n```",
        "```sh\npmat query \"$(pmat prompt --list)\"\n```",
        "```sh\nX=\"$(pmat prompt --list)\" pmat query x\n```",
        "```sh\njq . <<< \"$(pmat prompt --list)\"\n```",
        "```sh\nX=`pmat prompt --list`\n```",
        "```sh\nclaude mcp add x -- npx pmat prompt --list\n```",
        "```sh\npmat query 'open\npmat prompt --list\n```",
        "```\npmat prompt --list\n```",
        "```text\npmat prompt --list\n```",
        "```json\n{\"command\": \"pmat\", }\n```",
        "```json\n{\"note\": \"pmat prompt --list\"}\n```",
        "> ```sh\n> pmat prompt --list\n> ```",
        "- ```sh\n  pmat prompt --list",
        "    pmat prompt --list",
        "Run pmat prompt --list for it.",
        "Run `pmat prompt\n--list` for it.",
        "Run ``pmat prompt --list`` for it.",
        "Run ```sh pmat prompt --list``` for it.",
        "<pre>pmat prompt --list</pre>",
        "<code>pmat query &quot;x&quot;</code>",
        "[pmat](https://crates.io/crates/pmat)",
    ];
    for markdown in forms {
        assert_eq!(Reading::of(markdown).unread.len(), 1, "{markdown}");
    }
}

#[test]
fn text_that_runs_no_pmat_is_left_alone() {
    let markdown = "`pmat` reads `.pmat/` and `pmat-book`, `pmat_query_code` is a tool.\n\
                    PMAT, [a page](https://crates.io/crates/pmat), <a href=\"http://x/pmat\">\n\
                    ```sh\ncargo install pmat\nclaude mcp add pmat http://x\n# pmat: ok\n\
                    cat /tmp/pmat-tools.json\n```\n```json\n{\"pmat\": {\"url\": \"x\"}}\n```\n\
                    ```\npmat/\n```\n";
    let reading = Reading::of(markdown);
    assert_eq!(reading.shown.len(), 1, "{:?}", reading.shown);
    assert_eq!(reading.shown[0].argv, ["pmat"]);
    assert!(reading.unread.is_empty(), "{:?}", reading.unread);
}

#[test]
fn a_mention_may_leave_arguments_out_and_a_typed_command_may_not() {
    assert!(Reading::of("`pmat analyze` and `pmat five-whys`")
        .refused()
        .is_empty());
    let typed = Reading::of("```sh\npmat analyze\npmat five-whys\n```");
    assert_eq!(typed.refused().len(), 2, "{:?}", typed.refused());
    let help = Reading::of("```sh\npmat --version\npmat context --help\npmat help tdg\n```");
    assert!(help.refused().is_empty(), "{:?}", help.refused());
}

#[test]
fn shell_text_splits_into_its_commands() {
    let commands = |text: &str| {
        Shell::read(1, text)
            .commands
            .into_iter()
            .map(|(line, words)| format!("{line}:{}", words.join("|")))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        commands("pmat query \"a \\\"b\\\" # c\" -G  # why"),
        ["1:pmat|query|a \"b\" # c|-G"]
    );
    assert_eq!(
        commands(
            "printf '%s\\n' '{\"a\":1}' \\\n  | pmat --mode mcp 2>/dev/null | jq '.x | length'"
        ),
        [
            "1:printf|%s\\n|{\"a\":1}",
            "2:pmat|--mode|mcp",
            "2:jq|.x | length"
        ]
    );
    assert_eq!(commands("a && b; c &\n\nd"), ["1:a", "1:b", "1:c", "3:d"]);
    assert_eq!(commands("# only a comment"), Vec::<String>::new());
}

#[test]
fn every_mcp_tool_count_and_name_in_the_readme_is_real() {
    let text = readme();
    let wrong = wrong_about_tools(&text);
    assert!(wrong.is_empty(), "README.md: {}", wrong.join("\n"));
    let stated = stated_tool_counts(&text).len();
    assert!(stated >= 8, "read only {stated} tool counts from README.md");

    let count = LIVE_MCP_TOOLS.len();
    let planted = [
        (format!("The {count}, in"), "The 19, in"),
        (format!("**all {count} tools"), "**all 19 tools"),
        ("`analyze_dag`".into(), "`analyze_dag`, `analyze_bogus`"),
        ("`analyze_satd`, ".into(), ""),
        ("`git_operation`".into(), "`git_operations`"),
    ];
    for (real, fake) in planted {
        assert!(text.contains(&real), "README.md no longer says {real}");
        let wrong = wrong_about_tools(&text.replacen(&real, fake, 1));
        assert_eq!(wrong.len(), 1, "{real} -> {fake}: {wrong:?}");
    }
}

#[test]
fn tool_counts_are_read_in_every_shape_the_readme_uses() {
    let text = "- 20 tools for x\nserves **all 21 tools, not\n#     tools: 7\n\
                | MCP Tools | 9 available |\n# 5\nThe 19, in the order of the manifest:\n";
    assert_eq!(
        stated_tool_counts(text),
        [(1, 20), (2, 21), (3, 7), (4, 9), (5, 5), (6, 19)]
    );
}

fn readme() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("README.md");
    std::fs::read_to_string(&path).expect("README.md is in the repository and in the package")
}
