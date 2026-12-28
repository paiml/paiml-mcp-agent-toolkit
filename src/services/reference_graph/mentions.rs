//! Names of definitions in files that are not source code: templates, configuration, documents.

use std::collections::{HashMap, HashSet};

/// How far a word in such a file counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Text {
    /// Code of another kind: every word can be a name.
    Code,
    /// Data and documents: a word counts only where it stands like a name in code.
    Prose,
    /// Text for people.
    Document,
}

/// What each kind of file holds. C code can ask a module for a name in quotes.
const KINDS: &[(Text, &[&str])] = &[
    (
        Text::Code,
        &[
            "pyx",
            "pxd",
            "pxi",
            "ipynb",
            "html",
            "htm",
            "jinja",
            "jinja2",
            "j2",
            "mako",
            "tmpl",
            "sh",
            "s",
            "tpl",
            "gotmpl",
            "gohtml",
            "makefile",
            "vue",
            "msx",
            "svelte",
            "astro",
            "mdx",
            "ejs",
            "hbs",
            "pug",
            "php",
            "erb",
            "twig",
            "liquid",
            "dockerfile",
            "csv",
            "tsv",
        ],
    ),
    (
        Text::Prose,
        &[
            "c", "cc", "cpp", "h", "hpp", "rs", "js", "ts", "java", "rb", "cs", "go", "toml",
            "cfg", "ini", "yaml", "yml", "json", "xml",
        ],
    ),
    (Text::Document, &["md", "rst", "txt"]),
];

/// A changelog names what is gone.
const HISTORY: &[&str] = &["change", "history", "news", "release"];

pub(super) fn kind_of(file: &std::path::Path) -> Option<Text> {
    let name = file.file_name()?.to_str()?.to_lowercase();
    let ending = name.rsplit('.').next()?;
    let mut kinds = KINDS.iter();
    let (kind, _) = kinds.find(|(_, endings)| endings.contains(&ending))?;
    (!is_history(&name)).then_some(*kind)
}

pub(super) fn is_history(name: &str) -> bool {
    HISTORY.iter().any(|word| name.starts_with(word))
}

/// Note where `text` mentions one of `names`.
pub(super) fn collect(
    text: &str,
    place: &str,
    kind: Text,
    names: &HashSet<&str>,
    found: &mut HashMap<String, String>,
) {
    for (number, line) in text.lines().enumerate() {
        for word in words(line) {
            if names.contains(word)
                && !found.contains_key(word)
                && (kind == Text::Code
                    || kind == Text::Document && is_told_about(line, word)
                    || stands_like_code(line, word))
            {
                found.insert(word.to_string(), format!("{place}:{}", number + 1));
            }
        }
    }
}

/// The same for a string in the source, which can be a template that holds code.
pub(super) fn collect_from_string(
    text: &str,
    place: &str,
    names: &HashSet<&str>,
    found: &mut HashMap<String, String>,
) {
    for line in text.lines() {
        for word in words(line) {
            if names.contains(word) && !found.contains_key(word) && stands_like_code(line, word) {
                found.insert(word.to_string(), place.to_string());
            }
        }
    }
}

/// `module.name`, `module:name`, `name(`, `"name"`, `` `name` ``, `.. class:: name` or
/// `from module import name`.
fn stands_like_code(line: &str, word: &str) -> bool {
    let is_directive = line.trim_start().starts_with(".. ") && line.contains(":: ");
    let is_import = line.trim_start().starts_with("from ") && line.contains(" import ");
    if is_directive || is_import || is_a_whole_value(line, word) {
        return true;
    }
    line.match_indices(word).any(|(at, _)| {
        let before = line[..at].chars().next_back();
        let after = line[at + word.len()..].chars().next();
        let inside_a_word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        if inside_a_word(before) || inside_a_word(after) {
            return false;
        }
        matches!(before, Some('.' | ':' | '`' | '~'))
            || matches!(after, Some('(' | '`'))
            || matches!(
                (before, after),
                (Some('"'), Some('"')) | (Some('\''), Some('\'')) | (Some('('), Some(')'))
            )
    })
}

/// A document that names it tells its readers to use it. A path to its file does not.
fn is_told_about(line: &str, word: &str) -> bool {
    is_made_up(word)
        && line.match_indices(word).any(|(at, _)| {
            !line[..at].ends_with(['/', '_', '-']) && !line[at + word.len()..].starts_with(".py")
        })
}

/// Not a plain word such as `name`, which says nothing about code.
fn is_made_up(word: &str) -> bool {
    word.trim_matches('_').contains('_') || word.chars().skip(1).any(char::is_uppercase)
}

/// `func: validate_key` in a configuration.
fn is_a_whole_value(line: &str, word: &str) -> bool {
    let line = line.trim();
    let before = line.strip_suffix(word).map(str::trim_end);
    // Alone on its line, as in a list of `autosummary`, or behind a key.
    let stands_alone =
        before.is_some_and(|before| before.is_empty() || before.ends_with([':', '=', '-']));
    stands_alone && is_made_up(word)
}

/// Modules whose public names a document lists: `.. automodule:: a.b` and `::: a.b`.
pub(super) fn listed_modules(text: &str, place: &str, found: &mut HashMap<String, String>) {
    for (number, line) in text.lines().enumerate() {
        let line = line.trim_start();
        let module = line
            .strip_prefix(".. automodule::")
            .or_else(|| line.strip_prefix("::: "));
        let Some(module) = module.map(str::trim) else {
            continue;
        };
        if let Some(name) = module.rsplit('.').next().filter(|name| is_name(name)) {
            found
                .entry(name.to_string())
                .or_insert_with(|| format!("{place}:{}", number + 1));
        }
    }
}

pub(super) fn line_with(source: &str, any_of: &[&str]) -> Option<usize> {
    let found = |line: &str| any_of.iter().any(|text| line.contains(text));
    source.lines().position(found).map(|line| line + 1)
}

pub(super) fn is_name(text: &str) -> bool {
    text.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && text.chars().all(|c| c.is_alphanumeric() || c == '_')
}

pub(super) fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|word| is_name(word))
}
