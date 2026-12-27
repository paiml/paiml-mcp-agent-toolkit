//! A copy of a package in which the library and every program are modules of one crate.
//!
//! rustc calls no public item of a library dead, because another package may use it. In a package
//! whose library serves its own programs that hides most of the dead code. Here the library is a
//! private module beside the programs, so the compiler decides about its public items too.
//!
//! The copy consists of links; only files that differ from the original are written. A line of a
//! copied file is the same line of the original.

use super::inactive::end_of_group;
use super::rustc_call::CrateKind;
use crate::cli::analysis::symbol_table::{mask_non_code, CommentSyntax};
use crate::services::reachability_edges::{self as edges, Target};
use anyhow::{Context, Result};
use regex::{Captures, Regex};
use std::collections::{BTreeMap, VecDeque};
use std::fmt::Write as _;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub(super) struct Library<'a> {
    /// As the programs name it.
    pub name: &'a str,
    pub root: &'a Path,
    pub public: Public<'a>,
}

/// What code outside the package can use.
#[derive(Debug, Clone, Copy)]
pub(super) enum Public<'a> {
    Everything,
    /// Only these items of the library root.
    Items(&'a [String]),
}

/// The folder with the copy, and the way back from its files to the originals.
pub(super) struct Shadow {
    folder: PathBuf,
    package: PathBuf,
    pub root: PathBuf,
}

/// The modules are named by this and `lib`, or the number of the program.
const MODULE: &str = "__pmat_";
const CALL: &str = "pub(crate) fn __pmat_call()";

impl Shadow {
    pub(super) fn build(
        folder: &Path,
        package: &Path,
        library: Option<&Library>,
        entries: &[PathBuf],
        kind: CrateKind,
    ) -> Result<Self> {
        let shadow = Self {
            folder: folder.to_path_buf(),
            package: package.to_path_buf(),
            root: folder.join("root.rs"),
        };
        let mut root = RootFile::default();
        if let Some(library) = library {
            let path = shadow.copy_library(library.root, &mut root)?;
            root.add_library(library, path)?;
        }
        for (n, entry) in entries.iter().enumerate() {
            let module = format!("{MODULE}{n}");
            let path = shadow.copy_program(&module, entry, library, &mut root)?;
            write!(root.items, "\n#[path = {path:?}] mod {module};")?;
            if read(&path)?.contains(CALL) {
                write!(root.calls, " {module}::__pmat_call();")?;
            }
        }
        fs::write(&shadow.root, root.text(kind))?;
        Ok(shadow)
    }

    /// The original of a file in the copy, or the file itself.
    pub(super) fn original(&self, file: &Path) -> PathBuf {
        let inside = file.strip_prefix(&self.folder).ok();
        // The first folder names the copy.
        let relative = inside.map(|p| p.components().skip(1).collect::<PathBuf>());
        relative.map_or_else(|| file.to_path_buf(), |p| self.package.join(p))
    }

    /// Which program a file of the copy belongs to.
    pub(super) fn entry_of(&self, file: &Path) -> Option<usize> {
        let mut parts = file.strip_prefix(&self.folder).ok()?.components();
        let module = parts.next()?.as_os_str().to_str()?;
        module.strip_prefix(MODULE)?.parse().ok()
    }

    fn copy_library(&self, root: &Path, crate_root: &mut RootFile) -> Result<PathBuf> {
        let module = format!("{MODULE}lib");
        let files = module_tree(root);
        let macros: Vec<&str> = files.values().flat_map(|s| exported_macros(s)).collect();
        for (file, source) in &files {
            let mut text = into_module(source, &module, &macros);
            if file == root {
                text = crate_root.take_extern_crates(&text);
                // All exported macros, also those that this build leaves out.
                text.push_str("\npub(crate) use crate::*;");
            }
            self.place(&module, file, &text)?;
        }
        Ok(self.copy_of(&module, root))
    }

    fn copy_program(
        &self,
        module: &str,
        root: &Path,
        library: Option<&Library>,
        crate_root: &mut RootFile,
    ) -> Result<PathBuf> {
        let files = module_tree(root);
        let macros: Vec<&str> = files.values().flat_map(|s| exported_macros(s)).collect();
        for (file, source) in &files {
            let mut text = into_module(source, module, &macros);
            if let Some(library) = library {
                let from = format!("{}::", library.name);
                text = replace_word(&text, &from, &format!("crate::{MODULE}lib::"));
                let itself = format!("extern crate {};", library.name);
                let alias = format!("use crate::{MODULE}lib as {};", library.name);
                text = text.replace(&itself, &alias);
            }
            if file == root {
                text = crate_root.take_extern_crates(&text);
                text.push_str(&macro_imports(&macros, source));
                if has_main(source) {
                    write!(text, "\n{CALL} {{ let _ = main(); }}\n")?;
                }
            }
            self.place(module, file, &text)?;
        }
        Ok(self.copy_of(module, root))
    }

    fn copy_of(&self, module: &str, file: &Path) -> PathBuf {
        let relative = file.strip_prefix(&self.package).unwrap_or(file);
        self.folder.join(module).join(relative)
    }

    /// Write one file of a copy. All its neighbours are links to the originals.
    fn place(&self, module: &str, file: &Path, text: &str) -> Result<()> {
        let relative = file
            .strip_prefix(&self.package)
            .with_context(|| format!("{} is outside the package", file.display()))?;
        let mut copy = self.folder.join(module);
        let mut original = self.package.clone();
        open_folder(&copy, &original)?;
        for part in relative.parent().into_iter().flat_map(Path::components) {
            copy.push(part);
            original.push(part);
            open_folder(&copy, &original)?;
        }
        copy.push(relative.file_name().context("a file has a name")?);
        if copy.is_symlink() {
            fs::remove_file(&copy)?;
        }
        Ok(fs::write(&copy, text)?)
    }
}

/// The root of the crate that holds all modules.
#[derive(Default)]
struct RootFile {
    attributes: String,
    /// Each `extern crate`, by the name that it brings.
    extern_crates: BTreeMap<String, String>,
    items: String,
    calls: String,
}

static EXTERN_CRATE: LazyLock<Regex> = LazyLock::new(|| {
    let item = r"((?:#\[[^\]]*\]\s*)*)(?:pub\s+)?extern\s+crate\s+(\w+)(?:\s+as\s+(\w+))?\s*;";
    Regex::new(item).expect("a valid pattern")
});
static EXPORTED_MACRO: LazyLock<Regex> = LazyLock::new(|| {
    let item =
        r"(?m)(^[^\n]*\n)?\s*#\[macro_export[^\]]*\]\s*(?:#\[[^\]]*\]\s*)*macro_rules!\s*(\w+)";
    Regex::new(item).expect("a valid pattern")
});

impl RootFile {
    fn add_library(&mut self, library: &Library, path: PathBuf) -> Result<()> {
        let module = format!("{MODULE}lib");
        let source = read(library.root)?;
        for limit in ["#![recursion_limit", "#![type_length_limit"] {
            let lines = source.lines().filter(|l| l.starts_with(limit));
            self.attributes.extend(lines.flat_map(|l| [l, "\n"]));
        }
        let itself = format!("extern crate self as {};", library.name);
        self.extern_crates.insert(library.name.to_string(), itself);
        let public = match library.public {
            Public::Everything => "pub ",
            Public::Items(kept) => {
                for name in kept {
                    write!(self.items, "\npub use {module}::{name};")?;
                }
                ""
            }
        };
        write!(self.items, "\n#[path = {path:?}] {public}mod {module};")?;
        write!(self.items, "\nuse {module}::*;")?;
        Ok(())
    }

    /// Only the root of a crate makes a package known to all modules, and only there may
    /// `#[macro_use]` load its macros.
    fn take_extern_crates(&mut self, source: &str) -> String {
        let taken = EXTERN_CRATE.replace_all(source, |found: &Captures| {
            let item = &found[0];
            let line_start = source[..found.get(0).map_or(0, |m| m.start())].rfind('\n');
            let before = &source[line_start.map_or(0, |n| n + 1)..];
            if before.trim_start().starts_with("//") {
                return item.to_string();
            }
            let name = found.get(3).or(found.get(2)).map_or("", |m| m.as_str());
            let known = self.extern_crates.entry(name.to_string());
            let known = known.or_insert_with(|| item.to_string());
            if !found[1].contains("macro_use") {
                return item.to_string();
            }
            *known = item.to_string();
            // The lines after it keep their numbers.
            item.chars().filter(|&c| c == '\n').collect()
        });
        taken.into_owned()
    }

    fn text(&self, kind: CrateKind) -> String {
        // The items that nobody calls from here are the dead ones.
        let start = match kind {
            CrateKind::Program => "fn main() {",
            CrateKind::Library => "#[doc(hidden)] pub fn __pmat_calls() {",
            CrateKind::Tests => "#[test] fn __pmat_calls() {",
        };
        let externs: Vec<&str> = self.extern_crates.values().map(String::as_str).collect();
        format!(
            "{}{}{}\n{start}{} }}\n",
            self.attributes,
            externs.join("\n"),
            self.items,
            self.calls
        )
    }
}

/// The macros that `#[macro_export]` puts into the root of the crate. One behind a `#[cfg]` may
/// not exist, so it is left out.
fn exported_macros(source: &str) -> Vec<&str> {
    let is_plain = |found: &Captures| {
        let before = found.get(1).map_or("", |m| m.as_str());
        let before = before.trim_start();
        !before.starts_with("#[cfg") && !before.starts_with("//!")
    };
    let found = EXPORTED_MACRO.captures_iter(source).filter(is_plain);
    found.filter_map(|c| Some(c.get(2)?.as_str())).collect()
}

/// Attribute macros that write the function out again with something around its body. rustc keeps
/// silent about unused code that a macro of another package wrote, so it would keep silent about
/// these functions.
static WRAPPER: LazyLock<Regex> = LazyLock::new(|| {
    let names = "instrument|contract|requires|ensures|invariant";
    let item = format!(r"#\[\s*(?:\w+\s*::\s*)*(?:{names})\b");
    Regex::new(&item).expect("a valid pattern")
});

/// The places of the attributes that `without_wrappers` takes out.
pub(super) fn wrappers(code: &str) -> Vec<Range<usize>> {
    let found = WRAPPER.find_iter(code);
    found
        .map(|m| m.start()..end_of_group(code.as_bytes(), m.start() + 1))
        .collect()
}

/// The source with blanks for the wrappers, on the same lines.
fn without_wrappers(source: &str) -> String {
    let code = mask_non_code(source, CommentSyntax::Rust);
    let mut text = source.to_string();
    for place in wrappers(&String::from_utf8_lossy(&code)) {
        let attribute = source.get(place.clone()).unwrap_or_default();
        let blank: String = attribute
            .bytes()
            .map(|b| if b == b'\n' { '\n' } else { ' ' })
            .collect();
        text.replace_range(place, &blank);
    }
    text
}

/// `crate::name` has to find an exported macro in the module too. A module with the same name is
/// in the way of the import.
fn macro_imports(macros: &[&str], source: &str) -> String {
    let has = |item: String| source.contains(&item);
    let is_new = |name: &&&str| {
        !has(format!("use {name};")) && !has(format!("mod {name};")) && !has(format!("mod {name} "))
    };
    let new = macros.iter().filter(is_new);
    new.map(|name| format!("\npub use crate::{name};"))
        .collect()
}

/// `crate::` means the module now, except before a macro, which stays in the root.
fn into_module(source: &str, module: &str, macros: &[&str]) -> String {
    let source = without_wrappers(source);
    let text = replace_word(&source, "crate::", &format!("crate::{module}::"));
    macros.iter().fold(text, |text, name| {
        let from = format!("crate::{module}::{name}!");
        text.replace(&from, &format!("crate::{name}!"))
    })
}

fn read(file: &Path) -> Result<String> {
    fs::read_to_string(file).with_context(|| format!("cannot read {}", file.display()))
}

/// Turn a link to a folder into a folder of links.
fn open_folder(copy: &Path, original: &Path) -> Result<()> {
    if copy.is_symlink() {
        fs::remove_file(copy)?;
    } else if copy.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(copy)?;
    for entry in fs::read_dir(original)? {
        let entry = entry?;
        link(&entry.path(), &copy.join(entry.file_name()))?;
    }
    Ok(())
}

#[cfg(unix)]
fn link(original: &Path, copy: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(original, copy)
}

#[cfg(not(unix))]
fn link(_original: &Path, _copy: &Path) -> std::io::Result<()> {
    Err(std::io::Error::other(
        "links to files need special rights on this system",
    ))
}

/// The files of a program: its root, its modules and what it includes as code.
pub(super) fn module_tree(root: &Path) -> BTreeMap<PathBuf, String> {
    let mut files = BTreeMap::new();
    // With each file: do its modules lie beside it, as those of a root do? They also do for a
    // file that `#[path]` or `include!` names.
    let mut queue = VecDeque::from([(root.to_path_buf(), true)]);
    while let Some((file, owns_folder)) = queue.pop_front() {
        let Ok(source) = fs::read_to_string(&file) else {
            continue;
        };
        let edges = edges::of(&source).into_iter();
        for edge in edges.filter(|e| !matches!(e.target, Target::Text(_))) {
            let found = edge.resolve(&file, owns_folder);
            let found = found.filter(|f| !files.contains_key(f));
            let owns_folder = !matches!(edge.target, Target::Module(_));
            queue.extend(found.map(|f| (f, owns_folder)));
        }
        files.insert(file, source);
    }
    files
}

fn has_main(source: &str) -> bool {
    let code = mask_non_code(source, CommentSyntax::Rust);
    let code = String::from_utf8_lossy(&code);
    code.contains("fn main(") || code.contains("criterion_main!")
}

/// Replace `from` where it starts a word.
fn replace_word(text: &str, from: &str, to: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut done = 0;
    for (at, _) in text.match_indices(from) {
        let before = text[..at].chars().next_back();
        if !before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            result.push_str(&text[done..at]);
            result.push_str(to);
            done = at + from.len();
        }
    }
    result.push_str(&text[done..]);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_extern_crate_goes_to_the_root_and_the_lines_stay() {
        let source =
            "#[cfg(unix)] #[macro_use]\nextern crate log;\nextern crate alloc as a;\n// extern crate no;\n";
        let mut root = RootFile::default();
        let rest = root.take_extern_crates(source);
        assert_eq!(rest, "\n\nextern crate alloc as a;\n// extern crate no;\n");
        let names: Vec<&String> = root.extern_crates.keys().collect();
        assert_eq!(names, ["a", "log"]);
        assert!(root.extern_crates["log"].starts_with("#[cfg(unix)]"));
    }

    #[test]
    fn a_wrapper_goes_and_the_places_stay() {
        let source =
            "#[p::contract(\"a]\",\n  b = c[1])]\nfn f() {}\n// #[contract]\n#[instrumented]\n";
        let expected =
            "                   \n            \nfn f() {}\n// #[contract]\n#[instrumented]\n";
        assert_eq!(without_wrappers(source), expected);
    }

    #[test]
    fn a_macro_is_imported_unless_its_name_is_taken() {
        let source = "pub mod a;\nmod b {}\nuse c;\nmod dd;\n";
        let imports = macro_imports(&["a", "b", "c", "d"], source);
        assert_eq!(imports, "\npub use crate::d;");
    }

    #[test]
    fn a_path_leads_into_the_module_and_a_macro_stays_in_the_root() {
        let source = "/// Doc.\n#[macro_export]\nmacro_rules! m { () => { $crate::f() } }\n\
            fn g() { crate::m!(); crate::f(); my_crate::f(); }\n\
            #[cfg(x)]\n#[macro_export]\nmacro_rules! n { () => {} }\n";
        let macros = exported_macros(source);
        assert_eq!(macros, ["m"]);
        let expected = "/// Doc.\n#[macro_export]\nmacro_rules! m { () => { $crate::lib::f() } }\n\
            fn g() { crate::m!(); crate::lib::f(); my_crate::f(); }\n\
            #[cfg(x)]\n#[macro_export]\nmacro_rules! n { () => {} }\n";
        assert_eq!(into_module(source, "lib", &macros), expected);
    }
}
