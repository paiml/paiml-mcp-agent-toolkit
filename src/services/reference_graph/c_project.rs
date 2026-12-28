//! Finds the C and C++ files of a project and who can link them, and lists the dead code.

use super::mentions::{self, words, Text};
use super::project::{is_copied, is_generated, Language, Package, Report, Strings};
use super::{c, Definition, Kind, Reference, SourceFile, Target};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Read every C and C++ file of the project around `path`, and report on those below `path`.
pub(crate) fn analyze(path: &Path) -> Report {
    super::project::analyze(path, &C)
}

const SOURCES: &[&str] = &[
    "c", "h", "cpp", "cc", "cxx", "c++", "hpp", "hh", "hxx", "h++", "ipp", "tpp", "tcc", "inl",
    "ixx", "cppm", "cu", "ino",
];

/// Files with code that the C parser does not read.
const RELATED: &[&str] = &[
    "def", "map", "sym", "exports", "ld", "lds", "asm", "y", "l", "yy", "ll", "ypp", "lpp", "inc",
    "m", "mm", "cl", "in", "xs", "i", "rl", "gperf", "re", "swift", "zig", "pl", "pm", "tbl",
    "opt", "awk", "am", "ac", "m4", "cmake", "build", "td", "ui", "qml", "sip", "f90", "f", "d",
];

/// Files that say nothing about code: pictures, translations, patches, archives.
const IGNORED: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "svg", "ico", "bmp", "ttf", "otf", "woff", "woff2", "po", "pot",
    "gmo", "patch", "diff", "orig", "gz", "xz", "zip", "tar", "bz2", "pdf", "o", "a", "so", "dll",
    "exe", "bin", "dat", "css", "wav", "mp3", "ogg", "tags",
];

const MANIFESTS: &[&str] = &[
    "CMakeLists.txt",
    "meson.build",
    "configure.ac",
    "configure.in",
    "Makefile.am",
    "Makefile",
    "GNUmakefile",
    "makefile",
    "Makefile.in",
];

struct C;

impl Language for C {
    fn manifest_in(&self, dir: &Path) -> Option<PathBuf> {
        let mut files = MANIFESTS.iter().map(|name| dir.join(name));
        files.find(|file| file.is_file())
    }

    fn is_source(&self, path: &Path) -> bool {
        let ending = path.extension().and_then(|ending| ending.to_str());
        ending.is_some_and(|ending| SOURCES.contains(&ending.to_lowercase().as_str()))
    }

    fn bases_know_subclasses(&self) -> bool {
        false
    }

    fn skipped(&self) -> &'static [&'static str] {
        &["node_modules", "CMakeFiles", "_deps"]
    }

    fn text_kind(&self, path: &Path) -> Option<Text> {
        let ending = path.extension().and_then(|ending| ending.to_str());
        let ending = ending.map(str::to_lowercase).unwrap_or_default();
        if RELATED.contains(&ending.as_str()) {
            return Some(Text::Code);
        }
        let name = path.file_name()?.to_string_lossy().to_lowercase();
        let is_other = mentions::is_history(&name) || IGNORED.contains(&ending.as_str());
        // The input of a generator can have any ending, such as `commands.spec`.
        mentions::kind_of(path).or((!is_other).then_some(Text::Prose))
    }

    fn read(&self, root: &Path, path: &Path) -> Option<(SourceFile, Strings)> {
        read(root, path)
    }

    fn judge(&self, root: &Path, files: &mut [SourceFile], strings: &[Strings]) -> Vec<Package> {
        judge(root, files, strings)
    }
}

fn read(root: &Path, path: &Path) -> Option<(SourceFile, Strings)> {
    let bytes = std::fs::read(path).ok()?;
    let source = String::from_utf8_lossy(&bytes);
    let relative = path.strip_prefix(root).unwrap_or(path);
    let mut file = SourceFile {
        path: path.to_path_buf(),
        module: relative.display().to_string(),
        is_test: is_test(relative),
        reference_only: is_generated(&source) || is_foreign(relative),
        ..SourceFile::default()
    };
    let strings = c::read(&source, &mut file)?;
    // A file that is included below a `static` function can call it.
    let late = strings.headers.late_includes.iter();
    let late = late.filter_map(|(name, _)| find_include(root, path, name));
    for text in late.filter_map(|path| std::fs::read(path).ok()) {
        let text = String::from_utf8_lossy(&text);
        let names = words(&text).map(|word| Target::Member(word.to_string()));
        let references = names.map(|to| Reference { by: None, to });
        file.references.extend(references);
    }
    Some((file, strings))
}

/// The file that `#include "name"` means, as far as the folders show it.
fn find_include(root: &Path, file: &Path, name: &str) -> Option<PathBuf> {
    let dirs = file.ancestors().skip(1);
    let dirs = dirs.take_while(|dir| dir.starts_with(root));
    let mut places = dirs.flat_map(|dir| ["", "include", "src"].map(|part| dir.join(part)));
    places
        .find(|place| place.join(name).is_file())
        .map(|place| place.join(name))
}

fn is_test(relative: &Path) -> bool {
    let file = relative.file_stem().and_then(|name| name.to_str());
    let folders = relative.parent().into_iter().flat_map(Path::iter);
    let names = folders.filter_map(|part| part.to_str()).chain(file);
    let mut words = names.flat_map(|name| name.split(|c: char| !c.is_alphanumeric()));
    words.any(|word| {
        let word = word.to_lowercase();
        let is_other = ["latest", "contest", "attest", "greatest"].contains(&word.as_str());
        let is_test = word.starts_with("test") || word.ends_with("test") || word.ends_with("tests");
        is_test && !is_other
            || ["mock", "mocks", "fuzz", "fuzzing", "fuzzer"].contains(&word.as_str())
    })
}

/// Code of others, and examples for readers.
fn is_foreign(relative: &Path) -> bool {
    let folders = [
        "deps",
        "3rdparty",
        "thirdparty",
        "third-party",
        "3rd_party",
        "subprojects",
        "submodules",
        "contrib",
        "gnulib",
        "gnulib-lib",
    ];
    let mut parts = relative.parent().into_iter().flat_map(Path::iter);
    is_copied(relative)
        || parts.any(|part| {
            let part = part.to_string_lossy().to_lowercase();
            folders.contains(&part.as_str())
                || ["example", "sample", "demo", "tutorial", "extern"]
                    .iter()
                    .any(|word| part.starts_with(word))
        })
}

/// Who can call a function that is not `static`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    /// The project builds only programs, or lists what others may use.
    Own,
    /// The project builds only a library.
    Library,
    /// It builds both, or does not say.
    Open,
}

impl Use {
    fn of(is_listed: bool, has_program: bool, has_library: bool) -> Self {
        match (is_listed, has_program, has_library) {
            (true, ..) | (_, true, false) => Self::Own,
            (_, false, true) => Self::Library,
            _ => Self::Open,
        }
    }
}

fn judge(root: &Path, files: &mut [SourceFile], strings: &[Strings]) -> Vec<Package> {
    let listed = crate::services::cargo_dead_code_analyzer::listed_public_api(root);
    let program = files
        .iter()
        .find(|file| is_program(file))
        .map(|file| file.path.clone());
    let builds = Builds::new(root, files);
    let library = builds.library(program.is_some());
    let whose = Use::of(listed.is_some(), program.is_some(), library.is_some());
    let known = Known::new(files, strings);
    for (file, strings) in files.iter_mut().zip(strings) {
        if is_included(file, &known.included) {
            file.definitions.iter_mut().for_each(|d| d.public = true);
        }
        if file.is_test && !builds.name(&file.path) {
            // Data for a test, such as the input of a compiler.
            file.reference_only = true;
            file.definitions.iter_mut().for_each(|d| d.implicit = true);
        }
        let names = listed.iter().flatten();
        let exports = names.map(|name| Target::Name(name.clone()));
        file.exports.extend(exports);
        let missing = known.missing_include(root, &file.path, strings);
        judge_file(file, &known, whose, missing.as_ref());
    }
    let package = |manifest: PathBuf, program: bool| Package {
        manifest,
        program,
        listed: whose == Use::Own,
        ..Package::default()
    };
    // A library inside a program is listed too, so that the report can name it.
    let library = library.map(|manifest| package(manifest, false));
    let program = program.map(|main| package(main, true));
    program.into_iter().chain(library).collect()
}

/// Say which functions others can call.
fn judge_file(file: &mut SourceFile, known: &Known, whose: Use, missing: Option<&(String, usize)>) {
    let is_header = c::is_header(&file.path);
    let is_c = file.path.extension().is_some_and(|ending| ending == "c");
    for definition in &mut file.definitions {
        let is_shown = is_header || known.declares(definition);
        if whose == Use::Library && is_shown && definition.public && !file.is_test {
            let export = Target::Name(definition.name.clone());
            file.exports.push(export);
        }
        // `static void printflike(1, 2) name(..)`: the parser took the macro for the name.
        // And `#define name other` gives the function another name.
        definition.implicit |= known.macros.contains(&definition.name);
        let missing = missing.filter(|(_, line)| definition.line < *line);
        let hook = definition.hook.take();
        let hook = hook.or_else(|| known.hook(definition, is_c));
        let hook = hook.or_else(|| caller_outside(definition, file.is_test, whose, is_shown));
        definition.hook = hook.or_else(|| missing.map(|(reason, _)| reason.clone()));
    }
}

/// Who may call a function that is not `static`, if the project does not say.
fn caller_outside(d: &Definition, is_test: bool, whose: Use, is_shown: bool) -> Option<String> {
    if is_test && d.public {
        return Some("a test runner may call it".to_string());
    }
    let is_open = whose == Use::Open || whose == Use::Library && !is_shown;
    (d.public && is_open).then(|| open_hook(d, is_shown))
}

fn open_hook(definition: &Definition, is_shown: bool) -> String {
    let name = definition.bases.first().map(|class| &class.name);
    match (name, is_shown) {
        (Some(class), _) => format!("other projects can use its class `{class}`"),
        (None, true) => "a header declares it, so other projects can call it".to_string(),
        (None, false) => "it is not `static`, so other projects can link it".to_string(),
    }
}

fn is_program(file: &SourceFile) -> bool {
    let mut names = file.definitions.iter().map(|d| d.name.as_str());
    !file.is_test
        && !file.reference_only
        && names.any(|name| {
            matches!(name, "main" | "wmain" | "WinMain" | "wWinMain")
                || name == "setup" && file.path.extension().is_some_and(|e| e == "ino")
        })
}

fn file_name(file: &SourceFile) -> Option<String> {
    let name = file.path.file_name()?;
    Some(name.to_string_lossy().into_owned())
}

/// `#include "part.c"`
fn is_included(file: &SourceFile, included: &HashSet<String>) -> bool {
    let name = file.path.file_name().and_then(|name| name.to_str());
    !c::is_header(&file.path) && name.is_some_and(|name| included.contains(name))
}

/// What the files say about each other.
struct Known {
    /// The functions that a header declares.
    declared: HashSet<String>,
    /// The functions that other files can call.
    open: HashSet<String>,
    classes: HashMap<String, Vec<String>>,
    namespaces: HashSet<String>,
    macros: HashSet<String>,
    /// The names of the files that others include.
    included: HashSet<String>,
    /// The parts of names that a macro puts together, with the place.
    prefixes: Vec<(String, String)>,
    suffixes: Vec<(String, String)>,
    infixes: Vec<(String, String)>,
    offered: HashMap<String, String>,
    /// The names of the files that the project holds.
    files: HashSet<String>,
}

impl Known {
    fn new(files: &[SourceFile], strings: &[Strings]) -> Self {
        let own = || files.iter().zip(strings).filter(|(file, _)| !file.is_test);
        let headers = own().filter(|(file, _)| c::is_header(&file.path));
        let declared = headers.flat_map(|(_, s)| s.headers.declared.iter().cloned());
        let functions = files.iter().flat_map(|file| &file.definitions);
        let open = functions.filter(|d| d.public && d.kind == Kind::Function);
        let all = || strings.iter().map(|strings| &strings.headers);
        let mut classes: HashMap<String, Vec<String>> = HashMap::new();
        for (name, bases) in all().flat_map(|headers| &headers.classes) {
            classes
                .entry(name.clone())
                .or_default()
                .extend(bases.iter().cloned());
        }
        let modules = strings.iter().flat_map(|strings| &strings.modules);
        let names = modules.filter_map(|path| path.rsplit('/').next());
        let place = |file: &SourceFile, (part, line): &(String, usize)| {
            let name = file.path.file_name().unwrap_or_default().to_string_lossy();
            (part.clone(), format!("{name}:{line}"))
        };
        let zipped = || files.iter().zip(strings);
        Self {
            declared: declared.collect(),
            open: open.map(|d| d.name.clone()).collect(),
            classes,
            namespaces: all().flat_map(|h| h.namespaces.iter().cloned()).collect(),
            macros: all().flat_map(|h| h.macros.iter().cloned()).collect(),
            included: names.map(str::to_string).collect(),
            prefixes: zipped()
                .flat_map(|(f, s)| s.prefixes.iter().map(move |p| place(f, p)))
                .collect(),
            suffixes: zipped()
                .flat_map(|(f, s)| s.suffixes.iter().map(move |p| place(f, p)))
                .collect(),
            infixes: zipped()
                .flat_map(|(f, s)| s.headers.infixes.iter().map(move |p| place(f, p)))
                .collect(),
            offered: all().flat_map(|h| h.offered.iter().cloned()).collect(),
            files: files.iter().filter_map(file_name).collect(),
        }
    }

    /// A file that only the build makes can call the functions above its `#include`.
    fn missing_include(
        &self,
        root: &Path,
        file: &Path,
        strings: &Strings,
    ) -> Option<(String, usize)> {
        let is_missing = |path: &str| {
            let is_known = path.contains('/') || self.files.contains(path);
            !is_known && find_include(root, file, path).is_none()
        };
        let mut paths = strings.headers.late_includes.iter().rev();
        let (path, line) = paths.find(|(path, _)| is_missing(path))?;
        Some((
            format!("it stands above `{path}`, a file that is not here"),
            *line,
        ))
    }

    /// The class of a method, but not the namespace of a function.
    fn class_of<'a>(&self, definition: &'a Definition) -> Option<&'a str> {
        let class = definition.bases.first().map(|base| base.name.as_str())?;
        (!self.namespaces.contains(class) || self.classes.contains_key(class)).then_some(class)
    }

    fn declares(&self, definition: &Definition) -> bool {
        self.declared.contains(&definition.name)
    }

    fn hook(&self, definition: &Definition, is_c: bool) -> Option<String> {
        if !definition.public && !is_c && self.open.contains(&definition.name) {
            return Some("a template can pick it among others with this name".to_string());
        }
        if let Some(word) = self.offered.get(&definition.name) {
            return Some(format!("a header offers it with `{word}`"));
        }
        self.pasted(&definition.name).or_else(|| {
            let class = self.class_of(definition)?;
            let base = self.outside_base(class, &mut HashSet::new())?;
            Some(match base == class {
                true => format!("no file here defines its class `{class}`"),
                false => format!("`{class}` extends `{base}`, which may call it"),
            })
        })
    }

    fn pasted(&self, name: &str) -> Option<String> {
        let mut prefixes = self.prefixes.iter();
        let mut suffixes = self.suffixes.iter();
        let mut infixes = self.infixes.iter();
        let (part, place) = prefixes
            .find(|(part, _)| name.starts_with(part.as_str()))
            .or_else(|| suffixes.find(|(part, _)| name.ends_with(part.as_str())))
            .or_else(|| infixes.find(|(part, _)| name.contains(part.as_str())))?;
        Some(format!("the macro in {place} builds names with `{part}`"))
    }

    /// The class itself, or a base at any distance, that no file of the project defines.
    fn outside_base<'a>(&'a self, class: &'a str, seen: &mut HashSet<&'a str>) -> Option<&'a str> {
        if !seen.insert(class) {
            return None;
        }
        let Some(bases) = self.classes.get(class) else {
            return Some(class);
        };
        bases.iter().find_map(|base| self.outside_base(base, seen))
    }
}

/// The build files, with their texts.
struct Builds(Vec<(PathBuf, String)>);

impl Builds {
    fn new(root: &Path, files: &[SourceFile]) -> Self {
        let own = files.iter().filter(|file| !file.reference_only);
        let folders = own.flat_map(|file| file.path.ancestors().skip(1));
        let folders: HashSet<&Path> = folders.filter(|dir| dir.starts_with(root)).collect();
        let is_build = |path: &PathBuf| {
            let ending = path.extension().and_then(|ending| ending.to_str());
            let name = path.file_name().and_then(|name| name.to_str());
            name.is_some_and(|name| MANIFESTS.contains(&name))
                || matches!(
                    ending,
                    Some("cmake" | "mk" | "am" | "bzl" | "bazel" | "gn" | "pro")
                )
        };
        let entries = folders
            .iter()
            .flat_map(|dir| std::fs::read_dir(dir).into_iter().flatten());
        let paths = entries.flatten().map(|entry| entry.path());
        let mut paths: Vec<PathBuf> = paths.filter(is_build).collect();
        paths.sort_by_key(|path| (path.iter().count(), path.clone()));
        let texts = paths
            .into_iter()
            .filter_map(|path| Some((path.clone(), std::fs::read_to_string(path).ok()?)));
        Self(texts.collect())
    }

    /// Some build file names this source file, or none exists that could.
    fn name(&self, file: &Path) -> bool {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        let stem = file.file_stem().unwrap_or_default().to_string_lossy();
        // `std.c` is no answer to the word `std`, but `test_std` names `test_std.c`.
        let is_named = |text: &str| {
            text.contains(&*name)
                || text.contains(&format!("{stem}.o"))
                || stem.to_lowercase().contains("test") && words(text).any(|word| word == stem)
        };
        self.0.is_empty() || self.0.iter().any(|(_, text)| is_named(text))
    }

    /// The build file that makes a library which others can link.
    fn library(&self, has_program: bool) -> Option<PathBuf> {
        let mut texts = self.0.iter();
        let installs = texts.any(|(_, text)| text.replace(' ', "").contains("install(TARGETS"));
        let is_open = |text: &str| makes_library(text, has_program && !installs);
        let found = self.0.iter().find(|(path, text)| {
            let is_foreign = path.parent().is_some_and(is_foreign);
            !is_foreign && is_open(text)
        });
        found.map(|(path, _)| path.clone())
    }
}

/// `only_shared`: a library that nothing installs is a part of the program.
fn makes_library(text: &str, only_shared: bool) -> bool {
    let text: String = text
        .lines()
        .map(|line| line.split('#').next().unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n");
    let compact: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" (", "(");
    let mut cmake = compact
        .split("add_library(")
        .skip(1)
        .map(|call| call.split(')').next().unwrap_or_default().to_string());
    let is_cmake = cmake.any(|call| {
        let has = |word: &str| call.split(' ').any(|part| part == word);
        let is_other = ["INTERFACE", "OBJECT", "IMPORTED", "ALIAS"]
            .iter()
            .any(|word| has(word));
        !is_other && (!only_shared || has("SHARED") || has("MODULE"))
    });
    let marks = [
        "shared_library(",
        "both_libraries(",
        "lib_LTLIBRARIES",
        "lib_LIBRARIES",
        "-shared",
        " library(",
    ];
    let has_mark = marks.iter().any(|mark| compact.contains(mark));
    is_cmake
        || has_mark
        || !only_shared && (compact.contains("static_library(") || compact.contains(".a:"))
}
