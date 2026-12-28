//! Finds the Lua files of a project and who can load them, and lists the dead code.

use super::mentions::{self, Text};
use super::project::{is_copied, is_generated, Language, Package, Report, Strings};
use super::{lua, SourceFile, Target};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Read every Lua file of the project around `path`, and report on those below `path`.
pub(crate) fn analyze(path: &Path) -> Report {
    super::project::analyze(path, &Lua)
}

/// Files that a program begins with. The second one belongs to a game engine.
const MAINS: &[&str] = &["main.lua", "conf.lua"];

struct Lua;

impl Language for Lua {
    fn manifest_in(&self, dir: &Path) -> Option<PathBuf> {
        rockspec_in(dir).or_else(|| {
            let mut files = MAINS.iter().map(|name| dir.join(name));
            files.find(|file| file.is_file())
        })
    }

    fn is_source(&self, path: &Path) -> bool {
        path.extension().is_some_and(|ending| ending == "lua")
    }

    fn bases_know_subclasses(&self) -> bool {
        false
    }

    fn skipped(&self) -> &'static [&'static str] {
        &["node_modules", "lua_modules", ".luarocks"]
    }

    fn text_kind(&self, path: &Path) -> Option<Text> {
        let ending = path.extension().and_then(|ending| ending.to_str());
        match ending {
            Some("vim" | "fnl" | "moon" | "tl" | "luau" | "nse" | "rockspec" | "ros") => {
                Some(Text::Code)
            }
            _ => mentions::kind_of(path),
        }
    }

    fn read(&self, root: &Path, path: &Path) -> Option<(SourceFile, Strings)> {
        read(root, path)
    }

    fn judge(&self, root: &Path, files: &mut [SourceFile], strings: &[Strings]) -> Vec<Package> {
        judge(root, files, strings)
    }
}

fn rockspec_in(dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let paths = entries.map(|entry| entry.path());
    let is_rockspec = |path: &PathBuf| path.extension().is_some_and(|e| e == "rockspec");
    paths.filter(is_rockspec).min()
}

fn read(root: &Path, path: &Path) -> Option<(SourceFile, Strings)> {
    let bytes = std::fs::read(path).ok()?;
    let source = String::from_utf8_lossy(&bytes);
    let relative = path.strip_prefix(root).unwrap_or(path);
    let mut file = SourceFile {
        path: path.to_path_buf(),
        module: module_of(relative),
        is_test: is_test(relative),
        reference_only: is_generated(&source) || is_foreign(relative),
        ..SourceFile::default()
    };
    let strings = lua::read(&source, &mut file)?;
    Some((file, strings))
}

/// `lua.a.b` for `lua/a/b.lua`, and `lua.a` for `lua/a/init.lua`
fn module_of(relative: &Path) -> String {
    let path = relative.with_extension("");
    let parts = path.iter().filter_map(|part| part.to_str());
    let mut parts: Vec<&str> = parts.collect();
    if parts.len() > 1 && parts.last() == Some(&"init") {
        parts.pop();
    }
    parts.join(".")
}

fn is_test(relative: &Path) -> bool {
    let path = relative.with_extension("");
    let parts = path.iter().filter_map(|part| part.to_str());
    let mut words = parts.flat_map(|part| part.split(|c: char| !c.is_alphanumeric()));
    words.any(|word| {
        matches!(
            word,
            "test" | "tests" | "spec" | "specs" | "testing" | "mock"
        )
    })
}

fn is_foreign(relative: &Path) -> bool {
    let mut parts = relative.parent().into_iter().flat_map(Path::iter);
    is_copied(relative)
        || parts.any(|part| {
            part == "deps"
                || part == "doc"
                || part == "docs"
                || part.to_string_lossy().starts_with("example")
        })
}

/// `bin = {` in `build.install` of the rockspec
fn installs_a_command(rockspec: &Path) -> bool {
    let text = std::fs::read_to_string(rockspec).unwrap_or_default();
    text.replace(' ', "").contains("bin={")
}

fn judge(root: &Path, files: &mut [SourceFile], strings: &[Strings]) -> Vec<Package> {
    let listed = crate::services::cargo_dead_code_analyzer::listed_public_api(root);
    let rockspec = rockspec_in(root);
    let has_command = rockspec.as_deref().is_some_and(installs_a_command);
    let mut mains = MAINS.iter().map(|name| root.join(name));
    let main = mains.find(|path| path.is_file());
    let whose = match &rockspec {
        _ if listed.is_some() => Use::Own,
        Some(_) => [Use::Library, Use::Open][usize::from(has_command)],
        None => [Use::Open, Use::Own][usize::from(main.is_some())],
    };
    let known = Known::new(files, strings);
    for (file, strings) in files.iter_mut().zip(strings) {
        let names = listed.iter().flatten();
        let exports = names.map(|name| Target::Name(name.clone()));
        file.exports.extend(exports);
        judge_file(file, strings, &known, whose);
    }
    let program = has_command || rockspec.is_none();
    let package = rockspec.or(main).map(|manifest| Package {
        manifest,
        program,
        listed: whose == Use::Own,
        ..Package::default()
    });
    package.into_iter().collect()
}

/// Say which functions something else can call.
fn judge_file(file: &mut SourceFile, strings: &Strings, known: &Known, whose: Use) {
    let is_loaded = known.loads(&file.module);
    if strings.tables.returned.is_some() && !is_loaded {
        let reason = "no code requires its file, so another program may load it";
        file.loaded_by_name = Some(reason.to_string());
    }
    if file.is_test && !is_loaded && !is_test(Path::new(last_part(&file.module))) {
        // Data for a test, such as the input of a documentation tool.
        file.reference_only = true;
        file.definitions.iter_mut().for_each(|d| d.implicit = true);
    }
    for definition in &mut file.definitions {
        let Some(table) = definition.bases.first() else {
            continue;
        };
        let table = table.name.as_str();
        let is_returned = strings.tables.returned.as_deref() == Some(table);
        let hook = known.holder(table, &file.module, strings);
        if whose == Use::Library && is_returned && hook.is_none() && !file.is_test {
            let export = Target::Name(definition.name.clone());
            file.exports.push(export);
        }
        let is_open = whose == Use::Open || whose == Use::Library && !is_returned;
        let open = || format!("other projects can get the table `{table}`");
        definition.hook = hook.or_else(|| is_open.then(open));
    }
}

/// Who can load the modules.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    /// The program itself, or the project lists what others may use.
    Own,
    /// Other projects install them.
    Library,
    /// The project does not say.
    Open,
}

struct Known {
    /// The modules that some file requires, and the first parts of their names.
    required: HashSet<String>,
    roots: HashSet<String>,
    /// The tables that any file makes.
    made: HashSet<String>,
    /// The modules and the global tables that some file takes as a whole, with the place.
    modules: HashMap<String, String>,
    globals: HashMap<String, String>,
}

impl Known {
    fn new(files: &[SourceFile], strings: &[Strings]) -> Self {
        let required = strings.iter().flat_map(|strings| strings.modules.iter());
        let required = required.map(|module| module.strip_suffix(".init").unwrap_or(module));
        let required: HashSet<String> = required.map(str::to_string).collect();
        let roots = required.iter().filter_map(|module| module.split_once('.'));
        let made = strings
            .iter()
            .flat_map(|strings| strings.tables.made.iter());
        let mut known = Self {
            roots: roots.map(|(first, _)| first.to_string()).collect(),
            required,
            made: made.cloned().collect(),
            modules: HashMap::new(),
            globals: HashMap::new(),
        };
        for (file, strings) in files.iter().zip(strings) {
            known.note_taken(file, strings);
        }
        known
    }

    fn note_taken(&mut self, file: &SourceFile, strings: &Strings) {
        let tables = &strings.tables;
        let name = file.path.file_name().unwrap_or_default().to_string_lossy();
        for (table, line) in &tables.taken {
            let place = format!("{name}:{line}");
            let modules = tables.required.iter().filter(|(alias, _)| alias == table);
            let modules = modules.map(|(_, module)| (last_part(module).to_string(), place.clone()));
            self.modules.extend(modules);
            if !tables.locals.contains(table) {
                self.globals.insert(table.clone(), place);
            }
        }
    }

    /// `require('a.b')` loads `lua/a/b.lua`. `require('b')` means another file, because the
    /// others write `a.` in front of the modules in that folder.
    fn loads(&self, module: &str) -> bool {
        let parts: Vec<&str> = module.split('.').collect();
        let mut names = (0..parts.len()).map(|at| (&parts[..at], parts[at..].join(".")));
        names.any(|(above, name)| {
            let is_root = !above.iter().any(|part| self.roots.contains(*part));
            is_root && self.required.contains(&name)
        })
    }

    /// Why something else may call every function in the table.
    fn holder(&self, table: &str, module: &str, strings: &Strings) -> Option<String> {
        let tables = &strings.tables;
        // `M.part.name`
        let first = table.split(['.', ':', '[']).next().unwrap_or(table);
        let is_global = !tables.locals.contains(first);
        let is_made =
            |name: &str| tables.made.contains(name) || is_global && self.made.contains(name);
        if table != "self" && !is_made(table) && (tables.given.contains(table) || !is_made(first)) {
            return Some(format!(
                "no file here makes the table `{table}`, so its owner may call it"
            ));
        }
        let own = tables.taken.get(table).map(|line| format!("line {line}"));
        let is_returned = tables.returned.as_deref() == Some(first);
        let module = self.modules.get(last_part(module)).filter(|_| is_returned);
        let global = self.globals.get(table).filter(|_| is_global);
        let place = own.or_else(|| module.or(global).cloned())?;
        Some(format!("{place} hands on the whole table `{table}`"))
    }
}

fn last_part(module: &str) -> &str {
    let module = module.strip_suffix(".init").unwrap_or(module);
    module.rsplit('.').next().unwrap_or(module)
}
