//! Finds the Go files of a project and who can import them, and lists the dead code.

use super::project::{is_generated, Language, Package, Report, Strings};
use super::{go, SourceFile, Target};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Read every Go file of the project around `path`, and report on those below `path`.
pub(crate) fn analyze(path: &Path) -> Report {
    super::project::analyze(path, &Go)
}

struct Go;

impl Language for Go {
    fn manifest_in(&self, dir: &Path) -> Option<PathBuf> {
        let mut files = ["go.work", "go.mod"].iter().map(|name| dir.join(name));
        files.find(|file| file.is_file())
    }

    fn is_source(&self, path: &Path) -> bool {
        path.extension().is_some_and(|ending| ending == "go")
    }

    fn bases_know_subclasses(&self) -> bool {
        false
    }

    /// `go build` reads neither `testdata` nor `vendor` for the project's own packages.
    fn skipped(&self) -> &'static [&'static str] {
        &["node_modules", "testdata", "vendor"]
    }

    fn read(&self, root: &Path, path: &Path) -> Option<(SourceFile, Strings)> {
        read(root, path)
    }

    fn judge(&self, root: &Path, files: &mut [SourceFile], _: &[Strings]) -> Vec<Package> {
        let listed = crate::services::cargo_dead_code_analyzer::listed_public_api(root);
        let package = self.manifest_in(root).map(|manifest| Package {
            manifest,
            program: files.iter().any(is_program),
            listed: listed.is_some(),
            ..Package::default()
        });
        let with_assembly = folders_with_assembly(files);
        for file in files.iter_mut().filter(|file| !file.is_test) {
            if let Some(package) = package.as_ref().filter(|_| is_open(root, file)) {
                file.all_public = !package.program;
                file.in_program = package.program && !package.listed;
            }
            let names = listed.iter().flatten();
            let names = names.filter_map(|name| name.rsplit('.').next());
            file.exports
                .extend(names.map(|name| Target::Name(name.to_string())));
            let folder = file.path.parent().unwrap_or(root);
            file.sealed &= !with_assembly.contains(folder);
        }
        package.into_iter().collect()
    }
}

fn read(root: &Path, path: &Path) -> Option<(SourceFile, Strings)> {
    let bytes = std::fs::read(path).ok()?;
    let source = String::from_utf8_lossy(&bytes);
    let relative = path.strip_prefix(root).unwrap_or(path);
    let folder = path.parent()?;
    let package = source
        .lines()
        .find_map(|line| line.strip_prefix("package "))?;
    let package = package.split_whitespace().next()?;
    let mut file = SourceFile {
        path: path.to_path_buf(),
        module: package.to_string(),
        scope: Some(folder.to_string_lossy().into_owned()),
        is_test: helps_tests(relative, package) || source.contains("\t\"testing\"\n"),
        reference_only: is_generated(&source) || is_example(relative),
        ..SourceFile::default()
    };
    let strings = go::read(&source, &mut file)?;
    Some((file, strings))
}

/// A test, or a file or package that tests use, such as `testing.go` or `fakes/`.
fn helps_tests(relative: &Path, package: &str) -> bool {
    let names = relative.iter().filter_map(|part| part.to_str());
    let mut names = names.chain([package]);
    names.any(|name| {
        let name = name.to_lowercase();
        ["test", "mock", "fake", "stub", "e2e", "fixture"]
            .iter()
            .any(|word| name.contains(word))
    })
}

fn is_example(relative: &Path) -> bool {
    let mut folders = relative.parent().into_iter().flat_map(Path::iter);
    folders.any(|part| {
        let part = part.to_string_lossy();
        part.starts_with('_') || part.contains("example")
    })
}

fn is_program(file: &SourceFile) -> bool {
    file.module == "main" && !file.is_test && !file.reference_only
}

/// Other modules can import the package.
fn is_open(root: &Path, file: &SourceFile) -> bool {
    let relative = file.path.strip_prefix(root).unwrap_or(&file.path);
    file.module != "main" && !relative.iter().any(|part| part == "internal")
}

/// Assembly can call a function by its name.
fn folders_with_assembly(files: &[SourceFile]) -> HashSet<PathBuf> {
    let folders = files.iter().filter_map(|file| file.path.parent());
    let folders: HashSet<&Path> = folders.collect();
    let has_assembly = |folder: &&Path| {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        let mut paths = entries.map(|entry| entry.path());
        paths.any(|path| path.extension().is_some_and(|ending| ending == "s"))
    };
    let folders = folders.into_iter().filter(has_assembly);
    folders.map(Path::to_path_buf).collect()
}
