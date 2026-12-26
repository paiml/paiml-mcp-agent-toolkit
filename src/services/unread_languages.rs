//! Names the languages that a command finds and does not read (GH-2733).
//!
//! `context` and `analyze satd` left out such files without a word: a project
//! with functions in Kotlin looked like one without functions.

use std::collections::BTreeMap;
use std::path::Path;

/// The languages that at least one of the two commands does not read: the
/// file extensions, and whether `context` and `analyze satd` read them.
const LANGUAGES: [(&str, &[&str], bool, bool); 16] = [
    ("Bash", &["sh", "bash"], cfg!(feature = "shell-ast"), false),
    ("C#", &["cs"], cfg!(feature = "csharp-ast"), true),
    ("Elixir", &["ex", "exs"], false, false),
    ("Erlang", &["erl"], false, false),
    ("Go", &["go"], cfg!(feature = "go-ast"), true),
    ("Haskell", &["hs"], false, true),
    ("Java", &["java"], cfg!(feature = "java-ast"), true),
    ("Kotlin", &["kt"], false, true),
    ("Lean", &["lean"], true, false),
    ("Lua", &["lua"], true, false),
    ("OCaml", &["ml"], false, true),
    ("PHP", &["php"], false, true),
    ("Ruby", &["rb"], false, true),
    ("SQL", &["sql"], false, false),
    ("Scala", &["scala"], false, true),
    ("Swift", &["swift"], false, true),
];

#[derive(Clone, Copy)]
pub enum Reader {
    Context,
    Satd,
}

/// The language of `path`, if it is one that not every command reads.
#[must_use]
pub fn language(path: &Path) -> Option<&'static str> {
    entry(path).map(|(name, ..)| name)
}

fn entry(path: &Path) -> Option<(&'static str, bool, bool)> {
    let extension = path.extension()?.to_str()?;
    let known = LANGUAGES.iter().find(|l| l.1.contains(&extension))?;
    Some((known.0, known.2, known.3))
}

/// The files below `root` that `reader` does not read: "2 Bash, 1 Scala".
#[must_use]
pub fn unread_languages(root: &Path, reader: Reader) -> Option<String> {
    let mut found = BTreeMap::new();
    let walk = ignore::WalkBuilder::new(root)
        .require_git(false)
        .add_custom_ignore_filename(".pmatignore")
        .filter_entry(|e| {
            let name = e.file_name().to_str();
            let other = ["target", "node_modules", "vendor", "build", "dist"];
            !name.is_some_and(|name| other.contains(&name))
        })
        .build();
    for file in walk.flatten().filter(|e| e.path().is_file()) {
        let Some((name, context, satd)) = entry(file.path()) else {
            continue;
        };
        let read = match reader {
            Reader::Context => context,
            Reader::Satd => satd,
        };
        if !read {
            *found.entry(name).or_insert(0) += 1;
        }
    }
    let found: Vec<_> = found
        .iter()
        .map(|(name, n)| format!("{n} {name}"))
        .collect();
    (!found.is_empty()).then(|| found.join(", "))
}

/// Say on stderr which files `command` left out.
pub fn report_unread(root: &Path, reader: Reader, command: &str) {
    if let Some(files) = unread_languages(root, reader) {
        eprintln!("⚠️  Not read: {files} file(s). `pmat {command}` does not read these languages.");
    }
}

#[cfg(test)]
#[path = "unread_languages_tests.rs"]
mod tests;
