//! The crates of the sovereign AI stack: which names belong to it, and which of them were renamed.
//!
//! pmat had nine lists of these names, and most of them knew only the old ones, so a project with
//! `aprender-compute` had "0 stack crates" (GH-2695).

use std::collections::BTreeSet;

/// `(old name, new name)`. crates.io calls each of the old ones deprecated or a compatibility
/// facade, and names the new one (checked on 2026-12-26).
const RENAMED: &[(&str, &str)] = &[
    ("batuta", "aprender-orchestrate"),
    ("certeza", "aprender-verify"),
    ("entrenar", "aprender-train"),
    ("provable-contracts", "aprender-contracts"),
    ("provable-contracts-cli", "aprender-contracts-cli"),
    ("provable-contracts-macros", "aprender-contracts-macros"),
    ("realizar", "aprender-serve"),
    ("renacer", "aprender-profile"),
    ("repartir", "aprender-distribute"),
    ("simular", "aprender-simulate"),
    ("trueno", "aprender-compute"),
    ("trueno-db", "aprender-db"),
    ("trueno-gpu", "aprender-gpu"),
    ("trueno-graph", "aprender-graph"),
    ("trueno-quant", "aprender-quant"),
    ("trueno-rag", "aprender-rag"),
    ("trueno-viz", "aprender-viz"),
    ("verificar", "aprender-verify-ml"),
];

/// Stack crates that still have their own name. `aprender` and every `aprender-*` belong to the
/// stack too. `probar` is not here: on crates.io that is a progress bar of somebody else, and
/// the one of the stack is `jugar-probar`.
const OWN_NAME: &[&str] = &[
    "alimentar",
    "bashrs",
    "copia",
    "decy",
    "depyler",
    "duende",
    "jugar",
    "jugar-probar",
    "manzana",
    "pacha",
    "pepita",
    "pmat",
    "pmcp",
    "presentar",
    "presentar-core",
    "presentar-terminal",
    "pzsh",
    "ruchy",
    "trueno-ublk",
    "trueno-zram-core",
    "whisper-apr",
];

/// The folders in which `pmat hooks --stack …`, `pmat stack` and the scaffolder look for the
/// repositories of the stack, next to each other. A folder keeps its name when a crate gets
/// a new one.
pub const STACK_REPOS: &[&str] = &[
    "trueno",
    "trueno-graph",
    "trueno-db",
    "trueno-rag",
    "trueno-viz",
    "trueno-zram-core",
    "aprender",
    "paiml-mcp-agent-toolkit",
    "certeza",
    "bashrs",
    "probar",
    "renacer",
    "presentar",
    "pmcp",
];

/// The new name of a crate that was renamed.
#[must_use]
pub fn new_name(crate_name: &str) -> Option<&'static str> {
    let renamed = RENAMED.iter().find(|(old, _)| *old == crate_name);
    renamed.map(|(_, new)| *new)
}

/// The names that nobody should add to a project any more.
pub fn old_names() -> impl Iterator<Item = &'static str> {
    RENAMED.iter().map(|(old, _)| *old)
}

/// Whether a crate belongs to the stack, under its old or its new name.
#[must_use]
pub fn is_stack_crate(crate_name: &str) -> bool {
    crate_name == "aprender"
        || crate_name.starts_with("aprender-")
        || OWN_NAME.contains(&crate_name)
        || new_name(crate_name).is_some()
}

/// The packages that a `Cargo.toml` asks for, in every table for dependencies: also those of a
/// workspace or of one platform. A renamed one (`package = "…"`) has the name of its package.
#[must_use]
pub fn dependencies(manifest: &str) -> BTreeSet<String> {
    let Ok(manifest) = manifest.parse::<toml::Table>() else {
        return BTreeSet::new();
    };
    let platforms = manifest.get("target").and_then(toml::Value::as_table);
    let platforms = platforms.into_iter().flat_map(|t| t.values());
    let tables = platforms
        .chain(manifest.get("workspace"))
        .filter_map(toml::Value::as_table)
        .chain([&manifest]);
    let kinds = |table: &toml::Table| {
        ["dependencies", "dev-dependencies", "build-dependencies"]
            .into_iter()
            .filter_map(|kind| table.get(kind)?.as_table().cloned())
            .collect::<Vec<_>>()
    };
    let package = |(key, spec): (String, toml::Value)| {
        let renamed = spec.get("package").and_then(toml::Value::as_str);
        renamed.map_or(key, ToString::to_string)
    };
    tables.flat_map(kinds).flatten().map(package).collect()
}

/// The stack crates among the [`dependencies`].
#[must_use]
pub fn stack_dependencies(manifest: &str) -> Vec<String> {
    let mut found = dependencies(manifest);
    found.retain(|name| is_stack_crate(name));
    found.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_and_new_names_belong_to_the_stack() {
        for (old, new) in RENAMED {
            assert!(is_stack_crate(old) && is_stack_crate(new), "{old} {new}");
            assert_eq!(new_name(old), Some(*new));
            assert_eq!(new_name(new), None, "{new} was renamed itself");
        }
        for foreign in ["serde", "probar", "aprenderx", "trueno2"] {
            assert!(!is_stack_crate(foreign), "{foreign}");
        }
    }

    #[test]
    fn dependencies_are_found_in_every_table() {
        let manifest = r#"
[package]
name = "trueno"
[dependencies]
serde = "1"
trueno = { package = "aprender-compute", version = "0.82" }
[dependencies.aprender-graph]
version = "0.82"
[dev-dependencies]
renacer = "0.10"
[build-dependencies]
provable-contracts = "0.3"
[target.'cfg(unix)'.dependencies]
pmcp = "2"
[workspace.dependencies]
aprender-db = "0.82"
"#;
        let expected = [
            "aprender-compute",
            "aprender-db",
            "aprender-graph",
            "pmcp",
            "provable-contracts",
            "renacer",
        ];
        assert_eq!(stack_dependencies(manifest), expected);
        assert!(dependencies(manifest).contains("serde"));
        assert!(stack_dependencies("[dependencies").is_empty());
    }
}
