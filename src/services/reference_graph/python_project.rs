//! Finds the files of a Python project and what its manifests say, and lists the dead code.

use super::mentions::is_name;
use super::project::{is_copied, is_generated, shown, Language, Package, Report, Strings};
use super::{python, Import, SourceFile, Target};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const MANIFESTS: &[&str] = &["pyproject.toml", "setup.py", "setup.cfg"];

/// Read every Python file of the project around `path`, and report on those below `path`.
pub(crate) fn analyze(path: &Path) -> Report {
    super::project::analyze(path, &Python)
}

struct Python;

impl Language for Python {
    fn manifest_in(&self, dir: &Path) -> Option<PathBuf> {
        Some(manifest_in(dir)?.0)
    }

    fn is_source(&self, path: &Path) -> bool {
        is_python(path)
    }

    fn is_one_repository(&self) -> bool {
        false
    }

    /// `__subclasses__` and `__init_subclass__`
    fn bases_know_subclasses(&self) -> bool {
        true
    }

    fn skipped(&self) -> &'static [&'static str] {
        &[
            "node_modules",
            "site-packages",
            "__pycache__",
            "venv",
            "virtualenv",
        ]
    }

    fn read(&self, root: &Path, path: &Path) -> Option<(SourceFile, Strings)> {
        read(root, path)
    }

    fn judge(&self, root: &Path, files: &mut [SourceFile], strings: &[Strings]) -> Vec<Package> {
        mark_test_folders(root, files);
        let packages = packages(root, files);
        add_listed_public_api(root, files);
        mark_loaded_by_name(root, files, strings);
        packages
    }
}

/// A plugin: no code imports the file, but some code loads modules by names that are data.
fn mark_loaded_by_name(root: &Path, files: &mut [SourceFile], strings: &[Strings]) {
    let product = || files.iter().zip(strings).filter(|(file, _)| !file.is_test);
    let loader = product().find_map(|(file, strings)| Some((file, strings.loader?)));
    let Some((loader, line)) = loader else {
        return;
    };
    let place = loader
        .path
        .strip_prefix(root)
        .unwrap_or(&loader.path)
        .display();
    let reason = format!("no code imports its file, but {place}:{line} loads modules by name");
    let imported: HashSet<&String> = product().flat_map(|(_, s)| &s.modules).collect();
    for file in files.iter_mut().filter(|file| !file.is_test) {
        if !names_of_the_module(file)
            .iter()
            .any(|name| imported.contains(name))
        {
            file.loaded_by_name = Some(reason.clone());
        }
    }
    // Where one file loads any module and takes any function from it, an import elsewhere does
    // not tell who else uses the module.
    let taker = strings
        .iter()
        .zip(files.iter())
        .find_map(|(strings, file)| {
            let line = strings.loader.and(strings.takes_by_name)?;
            let place = shown(root, &file.path);
            (!file.is_test && !file.reference_only)
                .then(|| format!("{place}:{line} takes functions by names that are data"))
        });
    for file in files.iter_mut().filter(|file| !file.is_test) {
        file.loaded_by_name = file.loaded_by_name.take().or_else(|| taker.clone());
    }
}

/// How an import can name the module: `folder.module`, `*.module` for an unknown folder, and
/// `.module` for a file outside of every package.
fn names_of_the_module(file: &SourceFile) -> [String; 3] {
    let is_package = file.path.ends_with("__init__.py");
    let folder = file.path.ancestors().nth(1 + usize::from(is_package));
    let outer = match folder.is_some_and(|dir| dir.join("__init__.py").exists()) {
        true => "*",
        false => "",
    };
    let folder = folder
        .and_then(Path::file_name)
        .and_then(|name| name.to_str());
    [folder.unwrap_or("*"), "*", outer].map(|folder| format!("{folder}.{}", file.module))
}

/// Names from `[dead_code] public_api`, the list that the analysis of Rust reads too.
/// `package.module.*` stands for every public name below that path.
fn add_listed_public_api(root: &Path, files: &mut [SourceFile]) {
    let listed =
        crate::services::cargo_dead_code_analyzer::listed_public_api(root).unwrap_or_default();
    for file in files.iter_mut().filter(|file| !file.is_test) {
        let relative = file
            .path
            .strip_prefix(root)
            .unwrap_or(&file.path)
            .with_extension("");
        let parts: Vec<&str> = relative.iter().filter_map(|part| part.to_str()).collect();
        let path = format!(".{}.", parts.join("."));
        for name in &listed {
            match name.strip_suffix('*') {
                Some(prefix) => file.all_public |= path.contains(&format!(".{prefix}")),
                None => file.exports.push(Target::Name(name.clone())),
            }
        }
    }
}

/// A manifest that names a package. Many projects have one only to configure a tool.
fn manifest_in(dir: &Path) -> Option<(PathBuf, String)> {
    MANIFESTS.iter().find_map(|name| {
        let file = dir.join(name);
        let text = std::fs::read_to_string(&file).ok()?;
        let names_a_package = match *name {
            "pyproject.toml" => ["[project]", "[tool.poetry]", "[build-system]"]
                .iter()
                .any(|section| text.contains(section)),
            "setup.cfg" => text.contains("[metadata]") || text.contains("[options]"),
            _ => text.contains("setup(") || text.contains("setup ("),
        };
        names_a_package.then_some((file, text))
    })
}

/// `*.py`, or a script without an extension whose first line starts Python.
fn is_python(path: &Path) -> bool {
    use std::io::Read;
    match path.extension() {
        Some(extension) => extension == "py",
        None => {
            let mut start = [0; 64];
            let read = std::fs::File::open(path).and_then(|mut file| file.read(&mut start));
            let start = &start[..read.unwrap_or(0)];
            let first = start.split(|byte| *byte == b'\n').next().unwrap_or(start);
            first.starts_with(b"#!") && String::from_utf8_lossy(first).contains("python")
        }
    }
}

fn read(root: &Path, path: &Path) -> Option<(SourceFile, Strings)> {
    let bytes = std::fs::read(path).ok()?;
    let relative = path.strip_prefix(root).unwrap_or(path);
    let stem = path.file_stem()?.to_str()?;
    let module = match stem {
        "__init__" => path.parent()?.file_name()?.to_str()?,
        stem => stem,
    };
    let source = String::from_utf8_lossy(&bytes);
    let folder = relative.parent().and_then(|dir| dir.iter().next());
    let shown_only = ["doc", "docs", "example", "examples", "samples"];
    let is_example = folder.is_some_and(|folder| shown_only.iter().any(|name| folder == *name));
    let mut file = SourceFile {
        path: path.to_path_buf(),
        module: module.to_string(),
        is_test: is_test(relative, stem) || holds_tests(&source),
        reference_only: is_generated(&source)
            || is_example
            || relative
                .iter()
                .filter_map(|part| part.to_str())
                .any(|part| part.ends_with("stubs"))
            || stem.ends_with("_pb2")
            || is_copied(relative),
        ..SourceFile::default()
    };
    let strings = python::read(&source, &mut file)?;
    Some((file, strings))
}

/// A folder with a `conftest.py` holds tests, whatever its name is. The project's own folder can
/// have one too, next to everything else.
fn mark_test_folders(root: &Path, files: &mut [SourceFile]) {
    let folders: HashSet<PathBuf> = files
        .iter()
        .filter(|file| file.module == "conftest")
        .filter_map(|file| file.path.parent().map(Path::to_path_buf))
        .filter(|folder| folder != root)
        .collect();
    for file in files.iter_mut() {
        file.is_test |= file.path.ancestors().any(|dir| folders.contains(dir));
    }
}

/// A test file in a folder with a name of its own.
fn holds_tests(source: &str) -> bool {
    let lines = || source.lines().map(str::trim_start);
    let uses_a_runner = lines().any(|line| {
        [
            "import unittest",
            "import pytest",
            "from unittest import",
            "from pytest import",
        ]
        .iter()
        .any(|import| line.starts_with(import))
    });
    let is_a_test = |line: &str| {
        line.starts_with("def test_")
            || line.starts_with("async def test_")
            || line.starts_with("class ") && line.contains("TestCase)")
    };
    uses_a_runner && lines().any(is_a_test)
}

fn is_test(relative: &Path, stem: &str) -> bool {
    let folders = relative.parent().into_iter().flat_map(Path::iter);
    let directory = folders.filter_map(|part| part.to_str()).any(|part| {
        matches!(
            part,
            "test" | "testing" | "testsuite" | "testutil" | "testutils"
        ) || ["tests", "_test", "-test"]
            .iter()
            .any(|end| part.ends_with(end))
            || ["test-", "test_", "testdata"]
                .iter()
                .any(|start| part.starts_with(start))
    });
    directory
        || matches!(stem, "conftest" | "test" | "tests")
        || stem.starts_with("test_")
        || stem.ends_with("_test")
        || stem.ends_with("_tests")
}

/// Decide for each file whether other projects can import it, by the nearest manifest above it.
fn packages(root: &Path, files: &mut [SourceFile]) -> Vec<Package> {
    let listed = crate::services::cargo_dead_code_analyzer::listed_public_api(root).is_some();
    let package_in = |dir: &Path| {
        let (manifest, _) = manifest_in(dir)?;
        let found = package(dir, &manifest);
        Some(Package { listed, ..found })
    };
    let mut by_directory: HashMap<PathBuf, Option<Package>> = HashMap::new();
    for file in files.iter_mut().filter(|file| !file.is_test) {
        let above = file.path.ancestors().skip(1);
        let mut above = above.take_while(|dir| dir.starts_with(root));
        let dir = above.find(|dir| {
            let known = by_directory.entry(dir.to_path_buf());
            known.or_insert_with(|| package_in(dir)).is_some()
        });
        let package = dir.and_then(|dir| by_directory.get(dir)?.as_ref());
        if let Some(package) = package {
            mark_what_others_can_import(root, file, package);
        }
    }
    let mut packages: Vec<Package> = by_directory.into_values().flatten().collect();
    packages.sort_by(|a, b| a.manifest.cmp(&b.manifest));
    packages
}

fn mark_what_others_can_import(root: &Path, file: &mut SourceFile, package: &Package) {
    let relative = file.path.strip_prefix(root).unwrap_or(&file.path);
    let private = relative
        .iter()
        .filter_map(|part| part.to_str())
        .any(|part| part.starts_with('_') && !part.starts_with("__"));
    let is_face = is_face_of_a_package(&file.path) || package.modules.contains(&file.module);
    file.all_public = !private && (!package.program || is_face);
    file.importable = !package.program || !package.listed;
    file.in_program = package.program && !package.listed && !private;
}

/// The outermost `__init__.py`: `import package` offers all that it defines.
fn is_face_of_a_package(path: &Path) -> bool {
    let folder = path.parent().and_then(Path::parent);
    path.file_name().is_some_and(|name| name == "__init__.py")
        && folder.is_some_and(|folder| !folder.join("__init__.py").exists())
}

/// A directory can have more than one manifest. Each can name the commands.
fn package(dir: &Path, manifest: &Path) -> Package {
    let mut package = Package {
        manifest: manifest.to_path_buf(),
        ..Package::default()
    };
    let commands = [
        "[project.scripts]",
        "[project.gui-scripts]",
        "[tool.poetry.scripts]",
        "console_scripts",
        "gui_scripts",
        "scripts=",
        "scripts =",
    ];
    for name in MANIFESTS {
        let text = std::fs::read_to_string(dir.join(name)).unwrap_or_default();
        package.program |= commands.iter().any(|command| text.contains(command));
        package.entry_points.extend(entry_points(&text));
        package.modules.extend(single_modules(&text));
    }
    package
}

/// The names in `py_modules = ["bottle"]`, or in `setup.cfg` without the brackets.
fn single_modules(text: &str) -> Vec<String> {
    let lists = ["py_modules", "py-modules"].iter();
    let list = lists.filter_map(|key| {
        let (_, rest) = text.split_once(key)?;
        let rest = rest.trim_start_matches([' ', '=']);
        if let Some(list) = rest.strip_prefix('[') {
            return Some(list.split_once(']')?.0);
        }
        // The value goes on for as long as the lines are indented.
        let own = rest.split_inclusive('\n').enumerate();
        let mut own = own.take_while(|(i, line)| *i == 0 || line.starts_with([' ', '\t']));
        let length = own.by_ref().map(|(_, line)| line.len()).sum();
        rest.get(..length)
    });
    let names = list.flat_map(|list| list.split([',', '\n']));
    let names = names.map(|name| name.trim().trim_matches(['"', '\'']));
    let names = names.filter(|name| is_name(name));
    names.map(str::to_string).collect()
}

/// `package.module:function` in a manifest.
fn entry_points(text: &str) -> Vec<Import> {
    let part = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
    let paths = text.split(|c: char| !part(c) && c != ':');
    paths
        .filter_map(|path| {
            let (module, name) = path.split_once(':')?;
            let name = name.split('.').next().filter(|name| is_name(name))?;
            let module = module.rsplit('.').next().filter(|module| is_name(module))?;
            Some(Import {
                module: Some(module.to_string()),
                name: name.to_string(),
            })
        })
        .collect()
}
