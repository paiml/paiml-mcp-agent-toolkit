//! Cargo results that belong to this checkout (#2767).
//!
//! Cargo keeps one package of two checkouts in the same place of a shared target
//! folder and decides by file times whether its last result still holds. When the
//! files here are older than the last build of the other checkout, cargo takes the
//! result of the other one. Its JSON output says for each result if it was reused.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The results that were built from this checkout, one `time path` per line.
const OWN_RESULTS: &str = ".pmat/verify-results";

const UNDECIDED: &str = "error: could not tell: cargo kept using a result that this checkout did \
                         not build. Another checkout may build into the same target folder at the \
                         same time, or the source files are read-only. Set CARGO_TARGET_DIR to a \
                         folder of its own.";

/// A result of a package on this disk, not of a dependency from a registry.
struct Built {
    file: PathBuf,
    /// What to touch to have it built again.
    source: PathBuf,
    reused: bool,
}

/// The compiled results that `output` names. The run of a build script is not one
/// of them: cargo does not say whether it reused that.
fn results(output: &str) -> Vec<Built> {
    let parse = |line: &str| {
        let v: Value = serde_json::from_str(line).ok()?;
        let on_disk = v["package_id"].as_str()?.contains("path+file://");
        (on_disk && v["reason"] == "compiler-artifact").then_some(())?;
        Some(Built {
            file: v["filenames"][0].as_str()?.into(),
            source: v["target"]["src_path"].as_str()?.into(),
            reused: v["fresh"].as_bool()?,
        })
    };
    output.lines().filter_map(parse).collect()
}

/// The line that `OWN_RESULTS` holds for a file as it is now.
fn line_of(file: &Path) -> Option<String> {
    let time = file.metadata().ok()?.modified().ok()?;
    let nanos = time.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_nanos();
    Some(format!("{nanos} {}", file.display()))
}

fn own_results(project: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(project.join(OWN_RESULTS)).unwrap_or_default();
    text.lines().map(str::to_string).collect()
}

/// Remember what was built here, and drop what somebody has built again since.
fn remember(project: &Path, built: &[Built]) {
    let still_there = |l: &String| {
        let file = l.split_once(' ').map(|(_, file)| Path::new(file));
        file.and_then(line_of).as_ref() == Some(l)
    };
    let mut lines = own_results(project);
    lines.retain(still_there);
    lines.extend(built.iter().filter_map(|b| line_of(&b.file)));
    lines.sort_unstable();
    lines.dedup();
    // Without the file the next run builds once more than it has to.
    let _ = std::fs::create_dir_all(project.join(".pmat"));
    let _ = std::fs::write(project.join(OWN_RESULTS), lines.join("\n"));
}

/// Give the files a new time, so that cargo builds them again.
fn touch(built: &[Built]) {
    for b in built {
        let file = std::fs::File::options().append(true).open(&b.source);
        let _ = file.and_then(|f| f.set_modified(SystemTime::now()));
    }
}

/// Run cargo until every result was built by a run like this one, in this
/// checkout. `run` asks for JSON. A result of a plain `cargo build` is not known
/// here and is built again once.
///
/// `keep` remembers the results. It is for runs that end with the build: while
/// tests run, another checkout can already have replaced them.
pub(crate) fn run_here(
    project: &Path,
    keep: bool,
    mut run: impl FnMut() -> (bool, String),
) -> (bool, String) {
    for _ in 0..3 {
        let (ok, output) = run();
        let built = results(&output);
        let own = own_results(project);
        let is_ours = |b: &Built| !b.reused || line_of(&b.file).is_some_and(|l| own.contains(&l));
        if built.iter().all(is_ours) {
            if keep {
                remember(project, &built);
            }
            return (ok, output);
        }
        touch(&built);
    }
    (false, UNDECIDED.to_string())
}

#[cfg(test)]
#[path = "verify_fresh_tests.rs"]
mod tests;
