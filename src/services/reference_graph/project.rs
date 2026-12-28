//! What every language needs around the graph: the files of a project, the texts that can name a
//! definition, and the report.

use super::mentions::{self, Text};
use super::{answers, Answer, Definition, Id, Import, Kind, Outside, SourceFile};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// What differs from language to language.
pub(super) trait Language: Sync {
    /// The file in `dir` that makes it the root of a package.
    fn manifest_in(&self, dir: &Path) -> Option<PathBuf>;
    fn is_source(&self, path: &Path) -> bool;
    /// A class can learn which classes extend it.
    fn bases_know_subclasses(&self) -> bool;
    /// The packages of a repository use each other, so the outermost manifest counts.
    fn is_one_repository(&self) -> bool {
        true
    }
    /// Folders with code that belongs to others, or that a tool made.
    fn skipped(&self) -> &'static [&'static str];
    /// How far a word in a file that is no source code counts.
    fn text_kind(&self, path: &Path) -> Option<Text> {
        mentions::kind_of(path)
    }
    fn read(&self, root: &Path, path: &Path) -> Option<(SourceFile, Strings)>;
    /// Say for each file who can use it from outside, and list the packages.
    fn judge(&self, root: &Path, files: &mut [SourceFile], strings: &[Strings]) -> Vec<Package>;
}

/// What a file gives apart from its definitions: strings that may name a definition.
#[derive(Debug, Default)]
pub(crate) struct Strings {
    /// Each part of a string such as `"name"` or `"package.module:name"`, with its line.
    pub names: Vec<(String, usize)>,
    /// `f"visit_{kind}"`: the beginning of a name.
    pub prefixes: Vec<(String, usize)>,
    /// `f"{kind}_handler"`: the end of a name.
    pub suffixes: Vec<(String, usize)>,
    /// Longer texts, which can hold code, with their first lines.
    pub texts: Vec<(String, usize)>,
    /// Every module that the file imports, or may import: `folder.module`, `*.module` where the
    /// folder is not known, or `.module` where there is none.
    pub modules: Vec<String>,
    /// The line that loads modules whose names the program only knows while it runs.
    pub loader: Option<usize>,
    /// Strings that look like the path of a file.
    pub paths: Vec<String>,
    /// The line that goes through the contents of a module, or of a class.
    pub walks_module: Option<usize>,
    pub walks_class: Option<usize>,
    /// The line that takes something from an object by a computed name.
    pub takes_by_name: Option<usize>,
    /// The modules whose contents the file takes by computed names, or all at once.
    pub taken_modules: Vec<(String, usize)>,
    /// The parser did not understand a part of the file.
    pub broken: bool,
    pub headers: Headers,
    pub tables: Tables,
}

/// What a Lua file says about its tables, which take the place of modules and classes.
#[derive(Debug, Default)]
pub(crate) struct Tables {
    /// The tables that it makes.
    pub made: HashSet<String>,
    /// The table that it returns.
    pub returned: Option<String>,
    /// The names that it declares as `local`.
    pub locals: HashSet<String>,
    /// Names with another value, such as `window` in `window = open_window()`
    pub given: HashSet<String>,
    /// The tables that it goes through, or passes on as a whole, with the line.
    pub taken: HashMap<String, usize>,
    /// `local name = require('module')`
    pub required: Vec<(String, String)>,
}

/// What a C or C++ file says about definitions in other files.
#[derive(Debug, Default)]
pub(crate) struct Headers {
    /// The functions that it declares.
    pub declared: Vec<String>,
    /// The classes that it defines, with the names of their bases.
    pub classes: Vec<(String, Vec<String>)>,
    pub namespaces: Vec<String>,
    /// The macros that it defines.
    pub macros: Vec<String>,
    /// The parts that such a macro puts into the middle of a name: `kind ## _get_ ## name`
    pub infixes: Vec<(String, usize)>,
    /// The functions that it declares with a macro such as `LIB_API`, and that macro.
    pub offered: Vec<(String, String)>,
    /// The files that it includes below its first function, with the line.
    pub late_includes: Vec<(String, usize)>,
}

/// A definition that is dead, or may be.
#[derive(Debug, Clone)]
pub(crate) struct Finding {
    pub path: PathBuf,
    pub kind: Kind,
    pub name: String,
    pub line: usize,
    pub lines: usize,
    pub reason: String,
    pub in_test: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Report {
    pub files: usize,
    pub functions: usize,
    pub dead: Vec<Finding>,
    pub uncertain: Vec<Finding>,
    /// Definitions that the public API lists.
    pub exported: usize,
    pub packages: Vec<Package>,
    /// Files that the parser understood only in part.
    pub broken: Vec<PathBuf>,
}

/// A directory with a manifest that makes it installable.
#[derive(Debug, Clone, Default)]
pub(crate) struct Package {
    pub manifest: PathBuf,
    /// The manifest installs a command.
    pub program: bool,
    /// `[dead_code] public_api` tells what others may use, so the rest is private.
    pub listed: bool,
    /// The modules that `import` finds outside of every package.
    pub modules: Vec<String>,
    pub entry_points: Vec<Import>,
}

/// Read every source file of the project around `path`, and report on those below `path`.
pub(super) fn analyze(path: &Path, language: &dyn Language) -> Report {
    let root = project_root(path, language);
    let (sources, texts) = find_files(&root, language);
    let read: Vec<(SourceFile, Strings)> = sources
        .par_iter()
        .filter_map(|file| language.read(&root, file))
        .collect();
    let (mut files, strings): (Vec<_>, Vec<_>) = read.into_iter().unzip();
    let packages = language.judge(&root, &mut files, &strings);
    let outside = Outside {
        bases_know_subclasses: language.bases_know_subclasses(),
        ..outside(&root, &files, &strings, &texts, &packages)
    };
    let found = answers(&files, &outside);

    let mut report = Report {
        exported: found.exported,
        packages,
        ..Report::default()
    };
    let wanted = absolute(path);
    for (f, (file, strings)) in files.iter().zip(&strings).enumerate() {
        let Ok(below) = file.path.strip_prefix(&wanted) else {
            continue;
        };
        let shown = if below.as_os_str().is_empty() {
            path.to_path_buf()
        } else {
            path.join(below)
        };
        report.files += 1;
        if strings.broken {
            report.broken.push(shown.clone());
        }
        if !file.reference_only {
            add_findings(&mut report, &found.by_id, (f, file), &shown);
        }
    }
    report
}

/// The nearest directory with a manifest. Code outside `path` can use what is in it.
fn project_root(path: &Path, language: &dyn Language) -> PathBuf {
    let path = absolute(path);
    let above = path
        .ancestors()
        .take_while(|dir| !is_repository_above(&path, dir));
    let mut found = above
        .filter(|dir| dir.is_dir())
        .filter(|dir| language.manifest_in(dir).is_some());
    let nearest = found.next();
    let in_repository = path.ancestors().any(|dir| dir.join(".git").exists());
    let outermost = found
        .last()
        .filter(|_| in_repository && language.is_one_repository());
    let root = outermost.or(nearest);
    let own = if path.is_file() { path.parent() } else { None };
    root.or(own).unwrap_or(&path).to_path_buf()
}

/// The source files, and the other files that can name a definition.
fn find_files(root: &Path, language: &dyn Language) -> (Vec<PathBuf>, Vec<(PathBuf, Text)>) {
    let skipped = language.skipped();
    let walk = ignore::WalkBuilder::new(root)
        .filter_entry(move |entry| {
            let name = entry.file_name().to_str();
            name.is_none_or(|name| !skipped.contains(&name))
        })
        .build();
    let (mut sources, mut texts) = (Vec::new(), Vec::new());
    for entry in walk.filter_map(Result::ok) {
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let path = entry.into_path();
        if language.is_source(&path) {
            sources.push(path);
        } else if let Some(kind) = language.text_kind(&path) {
            texts.push((path, kind));
        }
    }
    sources.sort();
    texts.sort_by(|a, b| a.0.cmp(&b.0));
    (sources, texts)
}

/// Code of others that the project holds a copy of.
pub(super) fn is_copied(relative: &Path) -> bool {
    let folders = [
        "_vendor",
        "external",
        "_external",
        "vendor",
        "vendored",
        "third_party",
        "extern",
        "vendoring",
        "_vendored",
    ];
    let mut parts = relative.iter();
    parts.any(|part| folders.iter().any(|name| part == *name))
}

/// The first lines say that a program wrote the file.
pub(super) fn is_generated(source: &str) -> bool {
    let marks = [
        "do not edit",
        "do not modify",
        "@generated",
        "automatically generated by",
        "auto generated",
        "auto-generated",
        "* generated by ",
        "// generated by ",
        "scanner generated by flex",
        "parser, made by gnu bison",
    ];
    let mut lines = source.lines().take(20).map(str::to_lowercase);
    lines.any(|line| marks.iter().any(|mark| line.contains(mark)))
}

fn add_findings(
    report: &mut Report,
    answers: &HashMap<Id, Answer>,
    (f, file): (usize, &SourceFile),
    shown: &Path,
) {
    for (d, definition) in file.definitions.iter().enumerate() {
        report.functions += usize::from(definition.kind != Kind::Class);
        // What is inside an unused definition goes with it.
        let inside = definition
            .parent
            .is_some_and(|parent| !matches!(answers.get(&(f, parent)), Some(Answer::Used)));
        let (list, reason) = match answers.get(&(f, d)) {
            _ if inside && !may_be_used(answers, (f, d), definition) => continue,
            Some(Answer::Dead(reason)) => (&mut report.dead, reason),
            Some(Answer::Uncertain(reason)) => (&mut report.uncertain, reason),
            Some(Answer::Used) | None => continue,
        };
        list.push(Finding {
            path: shown.to_path_buf(),
            kind: definition.kind,
            name: definition.name.clone(),
            line: definition.line,
            lines: definition.end_line + 1 - definition.line,
            reason: reason.clone(),
            in_test: file.is_test,
        });
    }
}

/// The class around it may be in use, and it has an answer of its own.
fn may_be_used(answers: &HashMap<Id, Answer>, (f, d): Id, definition: &Definition) -> bool {
    let parent = definition
        .parent
        .and_then(|parent| answers.get(&(f, parent)));
    matches!(parent, Some(Answer::Uncertain(_)))
        && matches!(answers.get(&(f, d)), Some(Answer::Dead(_)))
}

pub(super) fn shown(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// `dir` lies above the repository that holds `path`.
fn is_repository_above(path: &Path, dir: &Path) -> bool {
    let repository = path.ancestors().find(|dir| dir.join(".git").exists());
    repository.is_some_and(|repository| !dir.starts_with(repository))
}

fn outside(
    root: &Path,
    files: &[SourceFile],
    strings: &[Strings],
    texts: &[(PathBuf, Text)],
    packages: &[Package],
) -> Outside {
    let definitions = files.iter().flat_map(|file| &file.definitions);
    let names: HashSet<&str> = definitions.map(|d| d.name.as_str()).collect();
    let entry_points = packages.iter().flat_map(|p| p.entry_points.clone());
    let mut outside = Outside {
        entry_points: entry_points.collect(),
        ..Outside::default()
    };
    for (file, strings) in files.iter().zip(strings).filter(|(file, _)| !file.is_test) {
        let place = shown(root, &file.path);
        add_strings(&mut outside, strings, &place, &names);
        if strings.broken {
            add_every_word(&mut outside, file, &place, &names);
        }
    }
    let tests = files.iter().filter(|file| file.is_test);
    let helpers = tests.flat_map(|file| file.definitions.iter().map(|d| d.name.as_str()));
    let of_tests = files.iter().zip(strings).filter(|(file, _)| file.is_test);
    let of_tests: Vec<&Strings> = of_tests.map(|(_, strings)| strings).collect();
    outside.named_in_tests = named_by(&of_tests, helpers.collect());
    for (path, kind) in texts {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let place = shown(root, path);
        mentions::collect(&text, &place, *kind, &names, &mut outside.mentions);
        mentions::listed_modules(&text, &place, &mut outside.listed_modules);
    }
    outside
}

/// The names that some string has or builds
fn named_by(strings: &[&Strings], names: HashSet<&str>) -> HashSet<String> {
    let whole = strings.iter().flat_map(|strings| &strings.names);
    let whole: HashSet<&str> = whole.map(|(name, _)| name.as_str()).collect();
    let builds = |name: &str, strings: &Strings| {
        let mut prefixes = strings.prefixes.iter();
        let mut suffixes = strings.suffixes.iter();
        prefixes.any(|(part, _)| name.starts_with(part))
            || suffixes.any(|(part, _)| name.ends_with(part))
    };
    let named = names
        .into_iter()
        .filter(|name| whole.contains(name) || strings.iter().any(|strings| builds(name, strings)));
    named.map(str::to_string).collect()
}

fn add_strings(outside: &mut Outside, strings: &Strings, place: &str, names: &HashSet<&str>) {
    let at = |(name, line): &(String, usize)| (name.clone(), format!("a string in {place}:{line}"));
    let known = strings.names.iter().map(at);
    for (name, place) in known.filter(|(name, _)| names.contains(name.as_str())) {
        outside.mentions.entry(name).or_insert(place);
    }
    for (text, place) in strings.texts.iter().map(at) {
        mentions::collect_from_string(&text, &place, names, &mut outside.mentions);
    }
    for (module, line) in &strings.taken_modules {
        let entry = outside.listed_modules.entry(module.clone());
        entry.or_insert_with(|| format!("{place}:{line}"));
    }
    let walk = |line: Option<usize>| line.map(|line| format!("{place}:{line}"));
    let (modules, classes) = (walk(strings.walks_module), walk(strings.walks_class));
    outside.walks_modules = outside.walks_modules.take().or(modules);
    outside.walks_classes = outside.walks_classes.take().or(classes);
    outside.prefixes.extend(strings.prefixes.iter().map(at));
    outside.suffixes.extend(strings.suffixes.iter().map(at));
}

/// The tree of a file with a syntax error has gaps, so every word of it counts.
fn add_every_word(outside: &mut Outside, file: &SourceFile, place: &str, names: &HashSet<&str>) {
    let bytes = std::fs::read(&file.path).unwrap_or_default();
    let text = String::from_utf8_lossy(&bytes);
    let others = others(names, file);
    mentions::collect(&text, place, Text::Code, &others, &mut outside.mentions);
    for definition in &file.definitions {
        let entry = outside.mentions.entry(definition.name.clone());
        entry.or_insert_with(|| format!("{place}, which has a syntax error,"));
    }
}

/// The names that `file` does not define itself. Their definition is no use of them.
fn others<'a>(names: &HashSet<&'a str>, file: &'a SourceFile) -> HashSet<&'a str> {
    let own: HashSet<&str> = file.definitions.iter().map(|d| d.name.as_str()).collect();
    names.difference(&own).copied().collect()
}
