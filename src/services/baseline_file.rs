//! A list of findings that a project already knows. A check fails only on what is not in it.

use anyhow::{Context, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize)]
struct Baseline<T> {
    #[serde(default = "Vec::new")]
    known: Vec<T>,
}

/// `None` if the project has no such file.
pub(crate) fn read_known<T: DeserializeOwned>(root: &Path, file: &str) -> Result<Option<Vec<T>>> {
    let path = root.join(file);
    if !path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path)?;
    let baseline: Baseline<T> =
        toml::from_str(&text).with_context(|| format!("cannot read {}", path.display()))?;
    Ok(Some(baseline.known))
}

/// Writes the list in its order, below the comment `header`.
pub(crate) fn write_known<T: Serialize + Ord>(
    root: &Path,
    file: &str,
    header: &str,
    mut known: Vec<T>,
) -> Result<()> {
    known.sort();
    let text = toml::to_string(&Baseline { known })?;
    let path = root.join(file);
    std::fs::write(&path, format!("{header}\n{text}"))
        .with_context(|| format!("cannot write {}", path.display()))
}
