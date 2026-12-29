//! Which features of a package compile to the same thing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Groups the declared features: two are in one group if `default + a` and `default + b` switch
/// on the same dependencies, and the same features that code, a target or `build.rs` names.
pub(super) fn same_builds(root: &Path, manifest: &toml::Value) -> Vec<Vec<String>> {
    let Some(features) = declared(manifest) else {
        return Vec::new();
    };
    let named = named_in_code(root, &features);
    let required = required_by_targets(manifest);
    let mut groups: BTreeMap<BTreeSet<String>, Vec<String>> = BTreeMap::new();
    for name in features.keys() {
        let effect = switched_on(&features, name)
            .into_iter()
            .filter(|f| !features.contains_key(f) || named.contains(f) || required.contains(f))
            .collect();
        groups.entry(effect).or_default().push(name.clone());
    }
    groups.into_values().collect()
}

fn declared(manifest: &toml::Value) -> Option<BTreeMap<String, Vec<String>>> {
    let table = manifest.get("features")?.as_table()?;
    let list = |value: &toml::Value| {
        let items = value.as_array().into_iter().flatten();
        items
            .filter_map(|i| i.as_str().map(str::to_string))
            .collect()
    };
    Some(
        table
            .iter()
            .map(|(name, value)| (name.clone(), list(value)))
            .collect(),
    )
}

/// Everything that `default` and `name` switch on, directly or through other features.
fn switched_on(features: &BTreeMap<String, Vec<String>>, name: &str) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut open = vec!["default".to_string(), name.to_string()];
    open.retain(|f| features.contains_key(f));
    while let Some(feature) = open.pop() {
        if seen.insert(feature.clone()) {
            open.extend(features.get(&feature).into_iter().flatten().cloned());
        }
    }
    seen
}

fn required_by_targets(manifest: &toml::Value) -> BTreeSet<String> {
    let kinds = ["lib", "bin", "test", "example", "bench"];
    let targets =
        kinds
            .iter()
            .filter_map(|kind| manifest.get(kind))
            .flat_map(|value| match value {
                toml::Value::Array(list) => list.iter().collect(),
                other => vec![other],
            });
    targets
        .filter_map(|target| target.get("required-features")?.as_array())
        .flatten()
        .filter_map(|name| name.as_str().map(str::to_string))
        .collect()
}

/// The features that a source file names. Loose on purpose: a quoted name on a line that says
/// `feature` counts, so a wrong match can only hide a finding.
fn named_in_code(root: &Path, features: &BTreeMap<String, Vec<String>>) -> BTreeSet<String> {
    let mut named = BTreeSet::new();
    let walk = ignore::WalkBuilder::new(root).build();
    for entry in walk.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|ending| ending != "rs") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            // What cannot be read may name every feature.
            return features.keys().cloned().collect();
        };
        for line in text
            .lines()
            .filter(|l| l.contains("feature") || l.contains("CARGO_FEATURE_"))
        {
            names_in_line(line, features, &mut named);
        }
    }
    named
}

fn names_in_line(
    line: &str,
    features: &BTreeMap<String, Vec<String>>,
    named: &mut BTreeSet<String>,
) {
    let quoted = line.split('"').skip(1).step_by(2);
    named.extend(
        quoted
            .filter(|q| features.contains_key(*q))
            .map(str::to_string),
    );
    for piece in line.split("CARGO_FEATURE_").skip(1) {
        let end = piece.find(|c: char| !c.is_ascii_alphanumeric() && c != '_');
        let variable = &piece[..end.unwrap_or(piece.len())];
        let same = |f: &&String| f.to_uppercase().replace('-', "_") == variable;
        named.extend(features.keys().filter(same).cloned());
    }
}
