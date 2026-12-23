//! Change values in the text of a TOML file and leave everything else as it is (GH-2710).
//!
//! `pmat config --set` and `pmat comply migrate` wrote the file anew from the values pmat
//! knows: the user's comments and every other key and section were gone.

use anyhow::{Context, Result};
use std::ops::Range;
use toml::{Table, Value};

/// A key with the sections it is in, and its new value. `None` removes the key.
type Change = (Vec<String>, Option<Value>);

/// Make the changes from `old` to `new` in `text`.
///
/// An error when a change cannot be made without touching anything else.
pub(crate) fn update(text: &str, old: &Table, new: &Table) -> Result<String> {
    let mut expected: Table = toml::from_str(text)?;
    let mut text = text.to_string();
    let mut changes = Vec::new();
    diff(&[], Some(old), new, &mut changes);
    for (path, value) in changes {
        let edited = edit(&text, &path, value.as_ref());
        put(&mut expected, &path, value);
        // Edited line by line: this finds every layout the editor does not understand.
        text = edited
            .filter(|text| toml::from_str::<Table>(text).is_ok_and(|now| now == expected))
            .with_context(|| {
                format!(
                    "`{}` cannot be changed without changing something else, so change it by hand",
                    path.join(".")
                )
            })?;
    }
    Ok(text)
}

fn diff(path: &[String], old: Option<&Table>, new: &Table, changes: &mut Vec<Change>) {
    let at = |key: &String| [path, std::slice::from_ref(key)].concat();
    for (key, value) in new {
        let before = old.and_then(|old| old.get(key));
        if let Value::Table(new) = value {
            diff(&at(key), before.and_then(Value::as_table), new, changes);
        } else if before != Some(value) {
            changes.push((at(key), Some(value.clone())));
        }
    }
    let gone = old
        .into_iter()
        .flatten()
        .filter(|(key, _)| !new.contains_key(key.as_str()));
    changes.extend(gone.map(|(key, _)| (at(key), None)));
}

/// Make a change in the parsed file.
fn put(mut table: &mut Table, path: &[String], value: Option<Value>) {
    let Some((key, sections)) = path.split_last() else {
        return;
    };
    for section in sections {
        let inner = table
            .entry(section.clone())
            .or_insert_with(|| Value::Table(Table::new()));
        let Value::Table(inner) = inner else { return };
        table = inner;
    }
    match value {
        Some(value) => table.insert(key.clone(), value),
        None => table.remove(key),
    };
}

/// Make a change in the text. `None` when the lines are not laid out as expected.
fn edit(text: &str, path: &[String], value: Option<&Value>) -> Option<String> {
    let (key, section) = path.split_last()?;
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let replace = |lines_of: Range<usize>, entry: &str| {
        let (before, after) = (&lines[..lines_of.start], &lines[lines_of.end..]);
        Some([&before.concat(), entry, &after.concat()].concat())
    };
    let end = if text.contains("\r\n") { "\r\n" } else { "\n" };

    if let Some(found) = entry(&lines, section, key) {
        let old = lines[found.clone()].concat();
        let new = value.map_or_else(|| Some(String::new()), |value| replace_value(&old, value));
        return replace(found, &new?);
    }
    let value = value?;
    // `section = { key = value }`
    if let Some((name, parent)) = section.split_last() {
        if let Some(found) = entry(&lines, parent, name) {
            let old = lines[found.clone()].concat();
            return replace(found, &replace_inline(&old, key, value)?);
        }
    }
    let Some(body) = body(&lines, section) else {
        let gap = match text {
            "" => "",
            _ if text.ends_with('\n') => end,
            _ => &end.repeat(2),
        };
        let section = section.join(".");
        return Some(format!("{text}{gap}[{section}]{end}{key} = {value}{end}"));
    };
    // Behind the last entry: comments below it often belong to the next section.
    let is_entry = |line: &&str| !line.trim().is_empty() && !line.trim().starts_with('#');
    let last = lines[body.clone()].iter().rposition(is_entry);
    let at = body.start + last.map_or(0, |last| last + 1);
    let gap = match lines[..at].last() {
        Some(line) if !line.ends_with('\n') => end,
        _ => "",
    };
    replace(at..at, &format!("{gap}{key} = {value}{end}"))
}

/// The lines below the header of a section, up to the next header.
fn body(lines: &[&str], section: &[String]) -> Option<Range<usize>> {
    let start = match section {
        [] => 0,
        _ => 1 + (lines.iter()).position(|line| header(line).as_deref() == Some(section))?,
    };
    let is_header = |line: &&str| line.trim_start().starts_with('[');
    let count = lines[start..].iter().position(is_header);
    Some(start..count.map_or(lines.len(), |count| start + count))
}

/// The lines of `key = value` in a section.
fn entry(lines: &[&str], section: &[String], key: &str) -> Option<Range<usize>> {
    let body = body(lines, section)?;
    let is_key = |line: &&str| {
        line.split_once('=')
            .is_some_and(|(name, _)| name.trim().trim_matches(['"', '\'']) == key)
    };
    let start = body.start + lines[body.clone()].iter().position(is_key)?;
    // The value ends with the first line where the entry is complete.
    let is_complete = |end: &usize| toml::from_str::<Table>(&lines[start..*end].concat()).is_ok();
    (start + 1..=body.end)
        .find(is_complete)
        .map(|end| start..end)
}

/// The names in a `[section.header]` line.
fn header(line: &str) -> Option<Vec<String>> {
    if !line.trim_start().starts_with('[') {
        return None;
    }
    let mut names = Vec::new();
    let mut table = toml::from_str::<Table>(line).ok()?;
    while let Some((name, inner)) = table.into_iter().next() {
        names.push(name);
        let Value::Table(inner) = inner else {
            return None;
        };
        table = inner;
    }
    Some(names)
}

/// `key = value # comment` with another value. `None` when a comment inside a value that
/// takes several lines would be lost.
fn replace_value(entry: &str, value: &Value) -> Option<String> {
    let (key, rest) = entry.split_once('=')?;
    // The comment starts at the first `#` behind a complete value.
    let comment = rest
        .match_indices('#')
        .map(|(at, _)| at)
        .find(|at| toml::from_str::<Table>(&format!("{key}={}", &rest[..*at])).is_ok());
    let (old, comment) = rest.split_at(comment.unwrap_or(rest.len()));
    if old.trim().contains('\n') && old.contains('#') {
        return None;
    }
    let (start, end) = (old.len() - old.trim_start().len(), old.trim_end().len());
    Some(format!(
        "{key}={}{value}{}{comment}",
        &old[..start],
        &old[end..]
    ))
}

/// `name = { key = value }` with another value for `key`.
fn replace_inline(entry: &str, key: &str, value: &Value) -> Option<String> {
    let is_name_end = |text: &str| text.ends_with(['{', ',', ' ', '\t', '"', '\'']);
    let open = entry.find('{')?;
    let mut places = entry.match_indices(key).map(|(at, _)| at);
    places.find_map(|at| {
        if at < open || !is_name_end(&entry[..at]) {
            return None;
        }
        let rest = entry[at + key.len()..].trim_start_matches(['"', '\'']);
        let rest = rest.trim_start().strip_prefix('=')?;
        let is_value =
            |end: &usize| toml::from_str::<Table>(&format!("x={}", &rest[..*end])).is_ok();
        let mut ends = rest.match_indices([',', '}']).map(|(end, _)| end);
        let (old, after) = rest.split_at(ends.find(is_value)?);
        let before = &entry[..entry.len() - rest.len()];
        let (start, end) = (old.len() - old.trim_start().len(), old.trim_end().len());
        Some(format!(
            "{before}{}{value}{}{after}",
            &old[..start],
            &old[end..]
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"# My settings
top = 1

[quality]   # strict
max_complexity  =  20   # agreed with "everyone" # twice
"min_coverage" = 85.0
name = "a # b"
# max_nesting = 3

# About the tools
[tools]
list = [
    "a=b",
    "c", # why c
]
plain = [
    "a",
]

[roadmap.git]
branch = "x"
[[mine]]
id = 7
"#;

    fn change(text: &str, old: &str, new: &str) -> Result<String> {
        let parse = |text: &str| toml::from_str::<Table>(text).expect("table");
        update(text, &parse(old), &parse(new))
    }

    #[test]
    fn a_change_leaves_every_other_line_alone() {
        let old = "[quality]\nmax_complexity = 20\nmin_coverage = 85.0\nname = 'a # b'";
        for (new, from, to) in [
            (
                "max_complexity = 5\nmin_coverage = 85.0\nname = 'a # b'",
                "=  20 ",
                "=  5 ",
            ),
            (
                "max_complexity = 20\nmin_coverage = 1.5\nname = 'a # b'",
                "= 85.0",
                "= 1.5",
            ),
            (
                "max_complexity = 20\nmin_coverage = 85.0\nname = 'c'",
                "\"a # b\"",
                "\"c\"",
            ),
            (
                "max_complexity = 20\nmin_coverage = 85.0",
                "name = \"a # b\"\n",
                "",
            ),
            (
                "max_complexity = 20\nmin_coverage = 85.0\nname = 'a # b'\nmax_nesting = 4",
                "name = \"a # b\"\n",
                "name = \"a # b\"\nmax_nesting = 4\n",
            ),
        ] {
            let changed = change(FILE, old, &format!("[quality]\n{new}")).expect(new);
            assert_eq!(changed, FILE.replacen(from, to, 1));
            let windows = FILE.replace('\n', "\r\n");
            let changed = change(&windows, old, &format!("[quality]\n{new}")).expect(new);
            assert_eq!(changed, FILE.replacen(from, to, 1).replace('\n', "\r\n"));
        }
        assert_eq!(change(FILE, old, old).expect("no change"), FILE);
    }

    #[test]
    fn nested_new_and_empty_places_are_found() {
        let nested = change(FILE, "", "roadmap.git.branch = 'y'").expect("nested");
        assert_eq!(nested, FILE.replace("\"x\"", "\"y\""));
        let list = change(FILE, "", "tools.plain = ['z']").expect("several lines");
        assert_eq!(list, FILE.replace("[\n    \"a\",\n]", "[\"z\"]"));
        let top = change(FILE, "", "other = true").expect("top");
        assert_eq!(top, FILE.replace("top = 1\n", "top = 1\nother = true\n"));

        let section = change(FILE, "", "[new]\nkey = 'v'").expect("section");
        assert_eq!(section, format!("{FILE}\n[new]\nkey = \"v\"\n"));
        assert_eq!(change("", "", "a.b = 1").expect("empty"), "[a]\nb = 1\n");
        let short = change("[a]\nb = 1", "", "[a]\nc = 2\n[d]\ne = 3").expect("no newline");
        assert_eq!(short, "[a]\nb = 1\nc = 2\n\n[d]\ne = 3\n");
        assert_eq!(
            change("[a]", "", "a.b = 1").expect("bare header"),
            "[a]\nb = 1\n"
        );
    }

    #[test]
    fn inline_tables_keep_their_layout() {
        let file = "[package]\nversion = \"1.0\"\n[dependencies]\n\
            a = {rust-version = \"1.0\", version=\"1.0\" , features = [\"x\", \"y\"] } # v\n\
            b = { \"version\" = \">=1, <2\" }\n";
        for (new, from, to) in [
            ("a.version = '2.0'", "version=\"1.0\" ", "version=\"2.0\" "),
            ("a.features = []", "[\"x\", \"y\"]", "[]"),
            ("b.version = '3'", "\">=1, <2\"", "\"3\""),
        ] {
            let changed = change(file, "", &format!("dependencies.{new}")).expect(new);
            assert_eq!(changed, file.replacen(from, to, 1));
        }
    }

    #[test]
    fn what_would_lose_something_is_refused() {
        for (text, new) in [
            (FILE, "tools.list = []"),
            ("quality = { max = 1, min = 2 }\n", "quality.new = 3"),
            ("quality.max = 1\n", "quality.max = 3"),
            ("quality = 1\n", "quality.max = 3"),
            ("text = '''\n[a]\n'''\n[a]\nb = 1\n", "a.b = 2"),
            ("not toml", "a.b = 2"),
        ] {
            assert!(change(text, "", new).is_err(), "{text}");
        }
        assert!(change("[a]\n", "a.b = 1", "").is_err(), "nothing to remove");
    }
}
