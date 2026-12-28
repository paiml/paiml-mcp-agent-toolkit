//! Finds the JavaScript and TypeScript files of a project and what its manifests say, and lists
//! the dead code.

use super::project::{is_copied, is_generated, Language, Package, Report, Strings};
use super::{script, Definition, SourceFile, Target};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const ENDINGS: &[&str] = &["js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts"];

/// Files that can load a script and call what is in it.
const PAGES: &[&str] = &[
    "html", "htm", "php", "ejs", "hbs", "pug", "erb", "twig", "liquid", "jsp", "cshtml",
];

/// Read every JavaScript and TypeScript file of the project around `path`, and report on those
/// below `path`.
pub(crate) fn analyze(path: &Path) -> Report {
    super::project::analyze(path, &Script)
}

struct Script;

impl Language for Script {
    fn manifest_in(&self, dir: &Path) -> Option<PathBuf> {
        let file = dir.join("package.json");
        file.is_file().then_some(file)
    }

    fn is_source(&self, path: &Path) -> bool {
        let ending = path.extension().and_then(|ending| ending.to_str());
        ending.is_some_and(|ending| ENDINGS.contains(&ending))
    }

    fn bases_know_subclasses(&self) -> bool {
        false
    }

    fn skipped(&self) -> &'static [&'static str] {
        &[
            "node_modules",
            "bower_components",
            "dist",
            "coverage",
            ".next",
            ".nuxt",
            ".yarn",
        ]
    }

    fn read(&self, root: &Path, path: &Path) -> Option<(SourceFile, Strings)> {
        read(root, path)
    }

    fn judge(&self, root: &Path, files: &mut [SourceFile], strings: &[Strings]) -> Vec<Package> {
        let packages = packages(root, files);
        add_listed_public_api(root, files);
        let foreign = foreign_packages(root, &packages);
        mark_what_no_code_imports(root, files, strings, &foreign);
        mark_what_a_path_names(root, files, strings);
        mark_stand_ins(files);
        files.iter_mut().for_each(mark_route);
        mark_scripts_of_pages(root, files);
        packages
    }
}

fn read(root: &Path, path: &Path) -> Option<(SourceFile, Strings)> {
    let bytes = std::fs::read(path).ok()?;
    let relative = path.strip_prefix(root).unwrap_or(path);
    let source = String::from_utf8_lossy(&bytes);
    let name = path.file_name()?.to_str()?;
    let stem = script::without_ending(name);
    let module = match stem {
        "index" => path.parent()?.file_name()?.to_str()?,
        stem => stem,
    };
    let shown_only = ["docs", "samples", "demo", "demos"];
    let folder = relative.parent().and_then(|dir| dir.iter().next());
    let is_example = folder.is_some_and(|folder| shown_only.iter().any(|name| folder == *name))
        || relative
            .iter()
            .any(|part| part == "example" || part == "examples");
    let mut file = SourceFile {
        path: path.to_path_buf(),
        module: module.to_string(),
        is_test: is_test(relative, stem),
        reference_only: is_generated(&source)
            || is_example
            || relative
                .iter()
                .any(|part| part == "generated" || part == "__generated__")
            || is_copied(relative)
            || name.contains(".d.")
            || is_packed(name, &source),
        ..SourceFile::default()
    };
    let strings = script::read(&source, &mut file)?;
    Some((file, strings))
}

/// The output of a bundler.
fn is_packed(name: &str, source: &str) -> bool {
    let words = [".min.", ".bundle.", "-min."];
    words.iter().any(|word| name.contains(word))
        || source.contains("__webpack_require__")
        || source.lines().take(50).any(|line| line.len() > 2000)
}

fn is_test(relative: &Path, stem: &str) -> bool {
    let folders = relative.parent().into_iter().flat_map(Path::iter);
    let mut folders = folders.filter_map(|part| part.to_str());
    let in_folder = folders.any(|part| {
        matches!(
            part,
            "test"
                | "tests"
                | "spec"
                | "specs"
                | "e2e"
                | "cypress"
                | "playwright"
                | "testing"
                | "fixtures"
                | "benchmark"
                | "benchmarks"
                | "bench"
        ) || part.starts_with("__") && part.ends_with("__")
            || part.ends_with("-tests")
            || part.ends_with("-test")
    });
    let mut parts = stem.split(['.', '-', '_']).skip(1);
    let whole = relative.to_string_lossy().to_lowercase();
    let whole = whole.replace(['.', '-', '_'], "");
    let helps = [
        "testhelper",
        "testutil",
        "testsetup",
        "setuptest",
        "mock",
        "testdouble",
        "fixture",
        "testdata",
    ];
    in_folder
        || helps.iter().any(|word| whole.contains(word))
        || matches!(stem, "test" | "tests" | "spec")
        || parts.any(|part| {
            matches!(
                part,
                "test" | "tests" | "spec" | "stories" | "story" | "e2e" | "cy" | "bench"
            )
        })
}

/// Decide for each file whether other projects can import it, by the nearest manifest above it.
fn packages(root: &Path, files: &mut [SourceFile]) -> Vec<Package> {
    let listed = crate::services::cargo_dead_code_analyzer::listed_public_api(root).is_some();
    let mut by_directory: HashMap<PathBuf, Option<Package>> = HashMap::new();
    for file in files.iter_mut().filter(|file| !file.is_test) {
        let above = file.path.ancestors().skip(1);
        let mut above = above.take_while(|dir| dir.starts_with(root));
        let dir = above.find(|dir| {
            let known = by_directory.entry(dir.to_path_buf());
            known.or_insert_with(|| package_in(dir, listed)).is_some()
        });
        let package = dir.and_then(|dir| by_directory.get(dir)?.as_ref());
        if let Some(package) = package {
            file.all_public = !package.program;
            file.importable = !package.program || !package.listed;
            file.in_program = package.program && !package.listed;
        }
    }
    let mut packages: Vec<Package> = by_directory.into_values().flatten().collect();
    packages.sort_by(|a, b| a.manifest.cmp(&b.manifest));
    packages
}

/// `"private": true` keeps npm from publishing it. Then nobody outside can import it.
fn package_in(dir: &Path, listed: bool) -> Option<Package> {
    let manifest = dir.join("package.json");
    let text = std::fs::read_to_string(&manifest).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let has = |key: &str| json.get(key).is_some_and(|value| !value.is_null());
    let is_private = json.get("private").and_then(serde_json::Value::as_bool) == Some(true);
    // Without a name and a version npm publishes nothing.
    let is_private = is_private || !has("name") || !has("version");
    let entries = ["main", "module", "exports", "types", "typings", "browser"];
    let offers_code = entries.iter().any(|key| has(key));
    Some(Package {
        manifest,
        program: is_private || has("bin") || !offers_code,
        listed: listed || is_private,
        ..Package::default()
    })
}

/// Names from `[dead_code] public_api`. `folder/file.*` stands for all that the file exports.
fn add_listed_public_api(root: &Path, files: &mut [SourceFile]) {
    let listed = crate::services::cargo_dead_code_analyzer::listed_public_api(root);
    for file in files.iter_mut().filter(|file| !file.is_test) {
        let relative = file.path.strip_prefix(root).unwrap_or(&file.path);
        let path = format!("/{}.", script::without_ending(&relative.to_string_lossy()));
        for name in listed.iter().flatten() {
            match name.strip_suffix('*') {
                Some(prefix) => file.all_public |= path.contains(&format!("/{prefix}")),
                None => file.exports.push(Target::Name(name.clone())),
            }
        }
    }
}

/// The packages that the manifests ask for and that are not part of the project.
fn foreign_packages(root: &Path, packages: &[Package]) -> HashSet<String> {
    let (mut own, mut asked) = (HashSet::new(), HashSet::new());
    let top = root.join("package.json");
    let manifests = packages.iter().map(|package| &package.manifest);
    for manifest in manifests.chain([&top]) {
        let text = std::fs::read_to_string(manifest).unwrap_or_default();
        let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        let name = json.get("name").and_then(serde_json::Value::as_str);
        own.extend(name.map(str::to_string));
        for list in ["dependencies", "devDependencies", "peerDependencies"] {
            let list = json.get(list).and_then(serde_json::Value::as_object);
            asked.extend(list.into_iter().flatten().map(|(name, _)| name.clone()));
        }
    }
    &asked - &own
}

/// `a` for `a/b/c`, `@a/b` for `@a/b/c`
fn package_of(path: &str) -> &str {
    let parts = if path.starts_with('@') { 2 } else { 1 };
    let end = path.match_indices('/').nth(parts - 1);
    end.map_or(path, |(at, _)| &path[..at])
}

/// The files that the imports of some files name.
#[derive(Default)]
struct Imported {
    /// Whole paths, from `./a` and `../a`.
    places: HashSet<String>,
    /// The ends of paths, from `@/a/b`.
    ends: HashSet<String>,
    /// The same with one part, which says less.
    names: HashSet<String>,
}

impl Imported {
    /// What the files that `counts` accepts import from the project.
    fn by(
        files: &[SourceFile],
        strings: &[Strings],
        foreign: &HashSet<String>,
        counts: impl Fn(&SourceFile) -> bool,
    ) -> Self {
        let mut found = Self::default();
        for (file, strings) in files.iter().zip(strings).filter(|(file, _)| counts(file)) {
            let modules = strings.modules.iter();
            for path in modules.filter(|path| !foreign.contains(package_of(path))) {
                found.add(file, path);
            }
        }
        found
    }

    fn add(&mut self, file: &SourceFile, path: &str) {
        let folder = file.path.parent().unwrap_or(Path::new(""));
        if path.starts_with('.') {
            let place = script::normal(&folder.join(path));
            let place = place.to_string_lossy();
            self.places
                .insert(script::without_ending(&place).to_string());
            return;
        }
        // `@/a/b`, `~/a/b` and `app/a/b` stand for `src/a/b`, `@scope/package/a/b` for `a/b`.
        let whole = script::without_ending(path);
        let after_one = whole.split_once('/').map(|(_, rest)| rest);
        let after_two = after_one.and_then(|rest| Some(rest.split_once('/')?.1));
        for end in [Some(whole), after_one, after_two].into_iter().flatten() {
            if end.contains('/') {
                self.ends.insert(end.to_string());
            } else if end != whole {
                self.names.insert(end.to_string());
            }
        }
    }

    fn has(&self, root: &Path, file: &SourceFile) -> bool {
        let path = file.path.to_string_lossy();
        let path = script::without_ending(&path);
        let mut parts = path.match_indices('/').map(|(at, _)| &path[at + 1..]);
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        let folder = Path::new(folder);
        let sources = ["src", "app", "lib", "source", "js", "ts"];
        let is_top = folder == root || sources.iter().any(|name| folder.ends_with(name));
        self.places.contains(path)
            || parts.any(|end| self.ends.contains(end))
            || is_top && self.names.contains(name)
    }
}

fn reason_to_load(files: &[SourceFile], strings: &[Strings]) -> String {
    let mut product = files.iter().zip(strings).filter(|(file, _)| !file.is_test);
    let loader = product.find_map(|(file, strings)| Some((&file.path, strings.loader?)));
    match loader {
        Some((place, line)) => {
            let name = place.file_name().unwrap_or_default().to_string_lossy();
            format!("no code imports its file, but {name}:{line} loads files by name")
        }
        None => "no code imports its file, so a tool or a framework may load it".to_string(),
    }
}

/// A tool, a framework or a page can load a file that no code imports.
fn mark_what_no_code_imports(
    root: &Path,
    files: &mut [SourceFile],
    strings: &[Strings],
    foreign: &HashSet<String>,
) {
    let by_tests = Imported::by(files, strings, foreign, |_| true);
    let by_product = Imported::by(files, strings, foreign, |file| !file.is_test);
    let reason = reason_to_load(files, strings);
    for file in files.iter_mut() {
        let imported = match file.is_test {
            true => &by_tests,
            false => &by_product,
        };
        // Jest puts a file from `__mocks__` in the place of the real one.
        let is_mock = file.path.iter().any(|part| part == "__mocks__");
        if is_mock || !imported.has(root, file) {
            file.loaded_by_name = Some(reason.clone());
        }
    }
}

/// The settings of a test runner give the path of a file with its first steps.
fn mark_what_a_path_names(root: &Path, files: &mut [SourceFile], strings: &[Strings]) {
    let mut named = Imported::default();
    for (file, strings) in files.iter().zip(strings) {
        for path in &strings.paths {
            named.add(file, path);
        }
    }
    for file in files.iter_mut().filter(|file| file.is_test) {
        if file.loaded_by_name.is_none() && named.has(root, file) {
            file.loaded_by_name = Some("the settings of a tool name its file".to_string());
        }
    }
}

/// A build can put a mock in the place of the real module, which exports the same names.
fn mark_stand_ins(files: &mut [SourceFile]) {
    let offers = |definition: &Definition| definition.public && definition.parent.is_none();
    let product = files.iter().filter(|file| !file.is_test);
    let names = product.flat_map(|file| file.definitions.iter().filter(|d| offers(d)));
    let names: HashSet<String> = names.map(|definition| definition.name.clone()).collect();
    for file in files.iter_mut().filter(|file| file.is_test) {
        let path = file.path.to_string_lossy().to_lowercase();
        let words = ["mock", "double", "stub", "fake"];
        if !words.iter().any(|word| path.contains(word)) {
            continue;
        }
        for definition in file.definitions.iter_mut().filter(|d| offers(d)) {
            if names.contains(&definition.name) {
                let reason = "it may stand in for the real one".to_string();
                definition.hook.get_or_insert(reason);
            }
        }
    }
}

/// A framework shows the default export of a file in a folder with this name.
fn mark_route(file: &mut SourceFile) {
    let special = [
        "page",
        "layout",
        "template",
        "loading",
        "error",
        "not-found",
    ];
    let is_special = special.contains(&file.module.as_str());
    let mut folders = file.path.parent().into_iter().flat_map(Path::iter);
    if !is_special && !folders.any(|part| part == "routes" || part == "pages") {
        return;
    }
    for name in file.aliases.get("default").into_iter().flatten() {
        let mut definitions = file.definitions.iter_mut();
        let own = definitions.find(|d| d.parent.is_none() && d.name == *name);
        if let Some(definition) = own {
            let reason = "a framework may show it by the name of its file".to_string();
            definition.hook.get_or_insert(reason);
        }
    }
}

/// A file without an import or an export shares its names with the page that loads it.
fn mark_scripts_of_pages(root: &Path, files: &mut [SourceFile]) {
    let is_page = |entry: &ignore::DirEntry| {
        let ending = entry.path().extension().and_then(|ending| ending.to_str());
        ending.is_some_and(|ending| PAGES.contains(&ending))
    };
    let mut entries = ignore::Walk::new(root).filter_map(Result::ok);
    let has_pages = entries.any(|entry| is_page(&entry));
    let scripts = files.iter_mut().filter(|file| !file.hides_names);
    for file in scripts.filter(|file| !file.is_test) {
        file.loaded_by_name = has_pages.then(|| "a page can load its file and call it".to_string());
    }
}
