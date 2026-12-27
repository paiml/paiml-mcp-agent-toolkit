//! The project that `pmat demo` looks at: a folder, or a repository to clone.

use super::{bail, Context, Path, PathBuf, Result};
use tempfile::TempDir;

/// The folder of the project. A clone goes away with it.
#[derive(Debug)]
pub(super) enum Project {
    Folder(PathBuf),
    Clone(TempDir),
}

impl Project {
    pub(super) fn path(&self) -> &Path {
        match self {
            Self::Folder(path) => path,
            Self::Clone(dir) => dir.path(),
        }
    }
}

/// `--repo`, else `--url`, else `--path`, else the current folder.
pub(super) fn project(
    path: Option<PathBuf>,
    url: Option<String>,
    repo: Option<String>,
) -> Result<Project> {
    let from_repo = repo.map(|repo| match clone_url(&repo) {
        Some(url) if !Path::new(&repo).exists() => (None, Some(url)),
        _ => (Some(PathBuf::from(repo)), None),
    });
    let (path, url) = from_repo.unwrap_or((path, url));
    if let Some(url) = url {
        return clone(&url);
    }
    let path = path.unwrap_or_else(|| PathBuf::from("."));
    let folder = path
        .canonicalize()
        .with_context(|| format!("no project at {}", path.display()))?;
    if !folder.is_dir() {
        bail!("{} is not a folder", path.display());
    }
    Ok(Project::Folder(folder))
}

/// The address of `gh:owner/name`, `owner/name` or an address; `None` for anything else.
pub(super) fn clone_url(repo: &str) -> Option<String> {
    if repo.contains("://") || repo.starts_with("git@") {
        return Some(repo.to_string());
    }
    let (owner, name) = repo.strip_prefix("gh:").unwrap_or(repo).split_once('/')?;
    let is_name = |s: &str| {
        let allowed = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
        s.starts_with(|c: char| c.is_ascii_alphanumeric()) && s.chars().all(allowed)
    };
    (is_name(owner) && is_name(name)).then(|| format!("https://github.com/{owner}/{name}"))
}

/// With the history, because the changes are counted from it.
fn clone(url: &str) -> Result<Project> {
    let dir = tempfile::Builder::new().prefix("pmat-demo-").tempdir()?;
    let mut git = std::process::Command::new("git");
    git.args(["clone", "--quiet", "--single-branch", "--", url])
        .arg(dir.path());
    let status = git.status().context("git could not be started")?;
    if !status.success() {
        bail!("git clone of {url} failed");
    }
    Ok(Project::Clone(dir))
}
