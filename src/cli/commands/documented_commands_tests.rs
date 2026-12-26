//! A document that tells the reader to run a `pmat` command must name one that pmat accepts
//! (GH-2727).

use super::on_big_stack;
use clap::{error::ErrorKind, CommandFactory, Parser};
use std::path::{Path, PathBuf};

/// The files whose commands a reader or an agent runs. Reports of the past are not among them.
const DOCUMENTS: [&str; 39] = [
    ".agents",
    ".claude/skills",
    "CLAUDE.md",
    "QUALITY.md",
    "README.md",
    "docs/CLAUDE_CODE_AGENT.md",
    "docs/CUDA_TDG_GUIDE.md",
    "docs/README.md",
    "docs/SEMANTIC-SEARCH-GUIDE.md",
    "docs/TDG_GUIDE.md",
    "docs/agent-instructions",
    "docs/api-universal-demo.md",
    "docs/cli-reference.md",
    "docs/clippy-automation-summary.md",
    "docs/examples/churn-analysis.md",
    "docs/examples/complexity-analysis.md",
    "docs/examples/quality-gate.md",
    "docs/examples/tdg-analysis.md",
    "docs/features/COMPLEXITY_ANALYSIS.md",
    "docs/features/JAVA-LANGUAGE-SUPPORT.md",
    "docs/features/MCP_INTEGRATION.md",
    "docs/features/QUALITY_GATES.md",
    "docs/features/SUBAGENT_SCAFFOLDING.md",
    "docs/features/big-o-analysis.md",
    "docs/features/deep-context-analysis.md",
    "docs/features/provability-analysis.md",
    "docs/features/satd-detection.md",
    "docs/features/technical-debt-gradient.md",
    "docs/features/webassembly-support.md",
    "docs/guides/ci-cd-tdg-integration.md",
    "docs/guides/github-actions-quality-gate.md",
    "docs/guides/interfaces-overview.md",
    "docs/mcp/README.md",
    "docs/operations/telemetry.md",
    "docs/quick-start.md",
    "docs/semantic-search",
    "docs/transactional-hashed-tdg.md",
    "docs/wasm-features.md",
    "rust-docs",
];

fn documents() -> Vec<(PathBuf, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let entries = DOCUMENTS.map(|start| walkdir::WalkDir::new(root.join(start)));
    let paths = entries
        .into_iter()
        .flatten()
        .map(|entry| entry.expect("a document").into_path());
    paths
        .filter(|path| path.extension().is_some_and(|end| end == "md"))
        .map(|path| {
            (
                path.clone(),
                std::fs::read_to_string(path).expect("a document"),
            )
        })
        .collect()
}

/// Where `<id>` or `$(date)` ends, if one starts here.
fn closing(c: char, next: char) -> Option<char> {
    match c {
        '<' if next.is_ascii_alphabetic() => Some('>'),
        '$' if next == '(' => Some(')'),
        _ => None,
    }
}

/// A pipe, a redirect, the next command, or a comment.
fn ends_command(c: char, next: char, between_words: bool) -> bool {
    matches!(c, '|' | '>' | '<' | ';' | '&' | ')')
        || between_words && (c == '#' || c == '2' && next == '>')
}

/// The arguments of a command line, up to a pipe, a redirect or a comment. `<id>` and `$(date)`
/// become `1`.
fn arguments(line: &str) -> Vec<String> {
    let (mut words, mut word, mut quote) = (Vec::new(), None::<String>, None);
    let mut rest = line.chars().peekable();
    while let Some(c) = rest.next() {
        let next = rest.peek().copied().unwrap_or(' ');
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (Some(_), _) => word.get_or_insert_default().push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, _) if closing(c, next).is_some() => {
                rest.find(|&end| Some(end) == closing(c, next));
                word.get_or_insert_default().push('1');
            }
            (None, '[') if word.is_none() => _ = rest.find(|&end| end == ']'), // `[OPTIONS]`
            (None, _) if ends_command(c, next, word.is_none()) => break,
            (None, _) if c.is_whitespace() => words.extend(word.take()),
            (None, _) => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

/// The commands in the code blocks and the inline code of a document, with their line numbers.
fn commands(text: &str) -> Vec<(usize, String)> {
    let command = |code: &str| {
        let code = code.trim_start_matches("$ ");
        code.strip_prefix("pmat ").map(ToString::to_string)
    };
    let mut found = Vec::new();
    let (mut fence, mut whole) = (false, String::new());
    for (index, line) in text.lines().enumerate() {
        let bare = line.trim();
        if bare.starts_with("```") || bare.starts_with("~~~") {
            fence = !fence;
            whole.clear();
        } else if fence {
            whole.push_str(bare.trim_end_matches('\\'));
            if !bare.ends_with('\\') {
                found.extend(command(&whole).map(|command| (index + 1, command)));
                whole.clear();
            }
        } else {
            let inline = line.split('`').skip(1).step_by(2).filter_map(command);
            found.extend(inline.map(|command| (index + 1, command)));
        }
    }
    found
}

/// Why pmat refuses this command. A command that only lacks an argument is a mention, not a call.
fn refusal(command: &str) -> Option<String> {
    let words = arguments(command);
    match words.first()?.as_str() {
        "foo" => return None,
        _ => {}
    }
    let words_hold_placeholder = words.iter().any(|word| word == "1");
    let line = std::iter::once("pmat".to_string()).chain(words);
    let error = crate::cli::Cli::try_parse_from(line).err()?;
    let first = error.to_string().lines().next().map(ToString::to_string);
    match error.kind() {
        ErrorKind::DisplayHelp
        | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
        | ErrorKind::DisplayVersion
        | ErrorKind::MissingRequiredArgument
        | ErrorKind::MissingSubcommand => None,
        ErrorKind::InvalidSubcommand if words_hold_placeholder => None, // `pmat analyze <command>`
        _ => first,
    }
}

#[test]
fn pmat_accepts_every_documented_command() {
    let (read, refused) = on_big_stack(|| {
        let (mut read, mut refused) = (0, Vec::new());
        for (path, text) in documents() {
            for (line, command) in commands(&text) {
                read += 1;
                if let Some(why) = refusal(&command) {
                    refused.push(format!("{}:{line}: pmat {command}: {why}", path.display()));
                }
            }
        }
        (read, refused)
    });
    assert!(read > 300, "only {read} commands found");
    assert!(refused.is_empty(), "{}", refused.join("\n"));
}

/// Targets failed at once, or `|| true` hid that pmat had refused the command.
#[test]
fn pmat_accepts_the_commands_of_the_makefile() {
    let (read, refused) = on_big_stack(|| {
        let makefile = Path::new(env!("CARGO_MANIFEST_DIR")).join("Makefile");
        let text = std::fs::read_to_string(makefile).expect("Makefile");
        let text = text.replace("\\\n", " ");
        let call = r"(?:\./)?(?:target/\w+/pmat|\bcargo run(?: --(?:release|quiet|bin pmat|manifest-path \S+))* --) ";
        let call = regex::Regex::new(call).expect("pattern");
        // `echo "make the binary"; ./target/release/pmat context`: a command ends with the
        // quotes that it is in.
        let calls = text.lines().flat_map(|line| {
            call.find_iter(line).filter_map(move |found| {
                let quoted = line[..found.start()].matches('"').count() % 2 == 1;
                let end = if quoted { '"' } else { '\n' };
                line[found.end()..].split(end).next()
            })
        });
        let calls: Vec<_> = calls.filter(|call| !call.starts_with(']')).collect();
        let refused = calls.iter().filter_map(|call| {
            let why = refusal(call)?;
            Some(format!("pmat {call}: {why}"))
        });
        (calls.len(), refused.collect::<Vec<_>>())
    });
    assert!(read > 50, "only {read} commands found");
    assert!(refused.is_empty(), "{}", refused.join("\n"));
}

/// The lists in the reference page: "- **-f, --format**: Output format (`summary`, `json`)".
#[test]
fn the_reference_page_lists_only_options_and_values_that_exist() {
    let (read, wrong) = on_big_stack(|| {
        let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("rust-docs/cli-reference.md");
        let text = std::fs::read_to_string(page).expect("the reference page");
        let item = regex::Regex::new(
            r"^- \*\*(?:-\w, )?--([a-z0-9-]+)\*\*:[^(]*(?:\(((?:`[^`]+`(?:, )?)+)\))?",
        );
        let item = item.expect("pattern");
        let root = crate::cli::Cli::command();
        let (mut read, mut wrong, mut command) = (0, Vec::new(), None);
        for (index, line) in text.lines().enumerate() {
            if let Some(name) = line
                .strip_prefix("##")
                .and_then(|title| title.split('`').nth(1))
            {
                let mut names = name.split_whitespace();
                command = names.try_fold(&root, |parent, name| parent.find_subcommand(name));
            }
            let (Some(command), Some(found)) = (command, item.captures(line)) else {
                continue;
            };
            read += 1;
            let option = command.get_arguments().find(|option| {
                let aliases = option.get_all_aliases().unwrap_or_default();
                option.get_long() == Some(&found[1]) || aliases.contains(&&found[1])
            });
            let Some(option) = option else {
                wrong.push(format!("line {}: no --{}", index + 1, &found[1]));
                continue;
            };
            let values = option.get_possible_values();
            let listed = found.get(2).map_or("", |list| list.as_str()).split('`');
            for value in listed.skip(1).step_by(2).filter(|_| !values.is_empty()) {
                if !values.iter().any(|known| known.matches(value, false)) {
                    wrong.push(format!("line {}: --{} {value}", index + 1, &found[1]));
                }
            }
        }
        (read, wrong)
    });
    assert!(read > 100, "only {read} options found");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The whole commands that a source file has in backticks, with their line numbers.
fn calls_in_backticks(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let codes = text.lines().enumerate().flat_map(|(index, line)| {
        line.split('`')
            .skip(1)
            .step_by(2)
            .map(move |code| (index + 1, code))
    });
    codes
        .map(|(line, code)| (line, code.strip_prefix("pmat ").unwrap_or_default()))
        .filter(|(_, command)| {
            let partly = ["{", "…", "...", "\\"]
                .iter()
                .any(|sign| command.contains(sign));
            // `pmat update` is handled before the parser.
            !partly && !command.starts_with("update")
        })
}

/// Messages and comments of the program, where they put a command in backticks. A command with a
/// value that only stands for one (`--limit N`) is a mention.
#[test]
fn pmat_accepts_the_commands_in_its_own_messages() {
    let (read, refused) = on_big_stack(|| {
        let (mut read, mut refused) = (0, Vec::new());
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for entry in walkdir::WalkDir::new(source) {
            let path = entry.expect("a source file").into_path();
            let name = path.to_string_lossy();
            if !name.ends_with(".rs") || name.contains("test") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("a source file");
            for (line, command) in calls_in_backticks(&text) {
                read += usize::from(!command.is_empty());
                let why = refusal(command).unwrap_or_default();
                if why.contains("unexpected argument") || why.contains("unrecognized") {
                    refused.push(format!("{name}:{line}: pmat {command}: {why}"));
                }
            }
        }
        (read, refused)
    });
    assert!(read > 500, "only {read} commands found");
    assert!(refused.is_empty(), "{}", refused.join("\n"));
}
