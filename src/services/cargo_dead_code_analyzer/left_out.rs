//! Items that look dead only because this machine left out the code that uses them.
//!
//! A function that only the Windows code calls is dead for a compiler on Linux. Deleting it breaks
//! Windows. The answer for such an item is "uncertain".

use super::inactive::{end_of_group, end_of_item, inactive_lines};
use super::shadow::wrappers;
use super::DeadItem;
use crate::cli::analysis::symbol_table::{mask_non_code, CommentSyntax};
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// These macros choose code by `cfg`. Their input is not valid Rust, so all of it counts.
static CHOICE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(?:cfg_if|cfg_select|match_cfg)!\s*\{").expect("a valid pattern")
});
/// A name, and the keyword before it if it is a definition.
static NAME: LazyLock<Regex> = LazyLock::new(|| {
    let name = r"\b(?:(fn|struct|enum|union|trait|type|const|static|mod)\s+)?([A-Za-z_]\w*)";
    Regex::new(name).expect("a valid pattern")
});

static CALL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b([A-Za-z_]\w*)\s*\(").expect("a valid pattern"));
/// They look like calls in a wrapper, and are its own words.
const WRAPPER_WORDS: [&str; 7] = [
    "instrument",
    "contract",
    "requires",
    "ensures",
    "invariant",
    "fields",
    "skip",
];

/// Take the uncertain items out of `dead`. `files` holds every file of the package that the
/// module tree names, with its text, and `compiled` says for each file which `cfg` values it was
/// compiled with.
pub(super) fn take_uncertain(
    dead: &mut Vec<(PathBuf, DeadItem)>,
    files: &BTreeMap<PathBuf, String>,
    compiled: impl Fn(&Path) -> Vec<BTreeSet<String>>,
) -> Vec<(PathBuf, DeadItem)> {
    let mut uses = Uses::default();
    for (file, source) in files {
        let mut names = BTreeSet::new();
        names_left_out(source, &compiled(file), &mut names);
        uses.add(file, source, names);
    }
    let mut uncertain = Vec::new();
    // What an uncertain item uses is uncertain too.
    loop {
        let is_named = |(file, item): &(PathBuf, DeadItem)| {
            let source = files.get(file).map_or("", String::as_str);
            uses.name(item, source)
        };
        let (found, rest): (Vec<_>, Vec<_>) = std::mem::take(dead).into_iter().partition(is_named);
        *dead = rest;
        if found.is_empty() {
            return uncertain;
        }
        for (file, item) in &found {
            let source = files.get(file).map_or("", String::as_str);
            let mut names = BTreeSet::new();
            names_in(item_at(&code_of(source), item.line), &mut names);
            uses.add(file, source, names);
        }
        uncertain.extend(found);
    }
}

/// The names that left-out code uses.
#[derive(Default)]
struct Uses {
    /// Each name, and the files that use it.
    names: BTreeMap<String, BTreeSet<PathBuf>>,
    /// Everything that such a file mentions.
    mentioned: BTreeMap<PathBuf, BTreeSet<String>>,
}

impl Uses {
    fn add(&mut self, file: &Path, source: &str, names: BTreeSet<String>) {
        if names.is_empty() {
            return;
        }
        for name in names {
            let files = self.names.entry(name).or_default();
            files.insert(file.to_path_buf());
        }
        let mentioned = self.mentioned.entry(file.to_path_buf());
        mentioned.or_insert_with(|| {
            let code = code_of(source);
            let words = NAME.captures_iter(&code);
            words.map(|word| word[2].to_string()).collect()
        });
    }

    /// `x.new()` can be any `new`. It is a method of `T` only if the file mentions `T`.
    fn name(&self, item: &DeadItem, source: &str) -> bool {
        let name = item.name.rsplit("::").next().unwrap_or_default();
        let Some(files) = self.names.get(name) else {
            return false;
        };
        let owners = owners_of(&code_of(source), item.line);
        let mentions = |file: &PathBuf| {
            let mentioned = self.mentioned.get(file);
            mentioned.is_some_and(|words| owners.iter().any(|owner| words.contains(owner)))
        };
        owners.is_empty() || files.iter().any(mentions)
    }
}

/// The types in the head of the `impl`, `struct`, `enum` or `trait` around an item.
fn owners_of(code: &str, line: usize) -> BTreeSet<String> {
    let mut owners = BTreeSet::new();
    let mut depth = 0;
    let before = &code[..start_of(code, line)];
    let Some(open) = before.rfind(|c| {
        depth += i32::from(c == '}') - i32::from(c == '{');
        depth < 0
    }) else {
        return owners;
    };
    let head = before[..open].rsplit([';', '{', '}']).next();
    let head = head.unwrap_or_default();
    let head = head.rsplit_once(" for ").map_or(head, |(_, owner)| owner);
    owners.extend(NAME.captures_iter(head).map(|word| word[2].to_string()));
    owners.retain(|name| name.len() > 1 && name.starts_with(char::is_uppercase));
    owners
}

fn code_of(source: &str) -> String {
    String::from_utf8_lossy(&mask_non_code(source, CommentSyntax::Rust)).into_owned()
}

fn names_left_out(source: &str, builds: &[BTreeSet<String>], names: &mut BTreeSet<String>) {
    let code = code_of(source);
    let left_out: Vec<_> = builds
        .iter()
        .map(|cfgs| inactive_lines(source, cfgs))
        .collect();
    for (n, line) in code.lines().enumerate() {
        let is_out = |lines: &Vec<std::ops::RangeInclusive<usize>>| {
            lines.iter().any(|lines| lines.contains(&(n + 1)))
        };
        if left_out.iter().all(is_out) {
            names_in(line, names);
        }
    }
    for found in CHOICE.find_iter(&code) {
        let end = end_of_group(code.as_bytes(), found.end() - 1);
        names_in(code.get(found.start()..end).unwrap_or_default(), names);
    }
    // The copy that rustc reads does not have these, and what they call.
    for place in wrappers(&code) {
        let calls = CALL.captures_iter(code.get(place).unwrap_or_default());
        let calls = calls.map(|call| call[1].to_string());
        names.extend(calls.filter(|name| !WRAPPER_WORDS.contains(&name.as_str())));
    }
}

fn names_in(code: &str, names: &mut BTreeSet<String>) {
    let used = NAME.captures_iter(code).filter(|c| c.get(1).is_none());
    names.extend(used.filter_map(|c| Some(c.get(2)?.as_str().to_string())));
}

/// The item that starts on a line.
fn item_at(code: &str, line: usize) -> &str {
    let start = start_of(code, line);
    let end = end_of_item(code.as_bytes(), start);
    code.get(start..=end).unwrap_or_default()
}

fn start_of(code: &str, line: usize) -> usize {
    let before = code.split_inclusive('\n').take(line.saturating_sub(1));
    before.map(str::len).sum()
}

#[cfg(test)]
mod tests {
    use super::super::DeadCodeKind;
    use super::*;

    fn item(name: &str, line: usize) -> (PathBuf, DeadItem) {
        let item = DeadItem {
            name: name.to_string(),
            kind: DeadCodeKind::Function,
            line,
            column: 1,
            message: String::new(),
            only_tests: false,
        };
        (PathBuf::from("a.rs"), item)
    }

    /// The names of the items that stay dead, and of the uncertain ones.
    fn split(source: &str, items: &[(&str, usize)]) -> (Vec<String>, Vec<String>) {
        let files = BTreeMap::from([
            (PathBuf::from("a.rs"), source.to_string()),
            (
                PathBuf::from("windows.rs"),
                "fn w() { from_file() }".to_string(),
            ),
        ]);
        let mut dead: Vec<_> = items.iter().map(|(name, line)| item(name, *line)).collect();
        let build = |file: &Path| match file.ends_with("a.rs") {
            true => vec![BTreeSet::from(["unix".to_string()])],
            false => Vec::new(),
        };
        let uncertain = take_uncertain(&mut dead, &files, build);
        let names = |items: Vec<(PathBuf, DeadItem)>| items.into_iter().map(|(_, i)| i.name);
        (names(dead).collect(), names(uncertain).collect())
    }

    #[test]
    fn an_item_that_other_platforms_use_is_uncertain_with_all_that_it_uses() {
        let source =
            "fn from_cfg() -> Result<u8, u8> { deeper() }\nfn deeper() {}\nfn from_file() {}\nfn dead() {}\n\
            #[cfg(windows)]\nfn w() { from_cfg() }\n#[cfg(unix)]\nfn u() { dead() }\n";
        let items = [
            ("from_cfg", 1),
            ("deeper", 2),
            ("from_file", 3),
            ("dead", 4),
        ];
        let (dead, uncertain) = split(source, &items);
        assert_eq!(dead, ["dead"]);
        assert_eq!(uncertain, ["from_cfg", "from_file", "deeper"]);
    }

    #[test]
    fn a_second_definition_and_a_comment_are_no_use() {
        let source = "fn a() {}\n#[cfg(windows)]\nfn a() { /* b */ }\nfn b() {}\n";
        assert_eq!(split(source, &[("a", 1), ("b", 4)]).0, ["a", "b"]);
    }

    #[test]
    fn a_method_is_named_only_where_its_type_is() {
        let source =
            "impl Ax {\n  fn new() {}\n}\nimpl<T> From<Ax> for Bx<T> {\n  fn new() {}\n}\n\
            #[cfg(windows)]\nfn w(a: Ax) { a.new() }\n";
        let (dead, uncertain) = split(source, &[("new", 2)]);
        assert_eq!((dead.len(), uncertain.len()), (0, 1));
        assert_eq!(owners_of(source, 5), BTreeSet::from(["Bx".to_string()]));
        // `windows.rs` calls some `from_file`, and mentions no `Cx`.
        let elsewhere = "impl Cx {\n  fn from_file() {}\n}\n";
        assert_eq!(split(elsewhere, &[("from_file", 2)]).0, ["from_file"]);
    }

    #[test]
    fn a_macro_that_chooses_by_cfg_uses_all_its_names() {
        let source = "fn a() {}\nfn b() {}\nfn c() { cfg_select! { windows => a(), _ => () } }\n";
        let (dead, uncertain) = split(source, &[("a", 1), ("b", 2)]);
        assert_eq!(
            (dead, uncertain),
            (vec!["b".to_string()], vec!["a".to_string()])
        );
    }
}
