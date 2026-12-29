//! Roadmap files, and the commands that change them.

use super::write_file;
use crate::cli::commands::WorkPriority;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

/// Two tickets and room for more.
pub(crate) const TWO_TICKETS: &str = "roadmap_version: '1.0'\ngithub_enabled: false\ngithub_repo: null\nroadmap:\n- id: PMAT-001\n  title: first\n  status: planned\n- id: PMAT-005\n  title: fifth\n  status: planned\n";

pub(crate) fn roadmap_path(project: &Path) -> PathBuf {
    project.join("docs/roadmaps/roadmap.yaml")
}

/// Write `yaml` as the roadmap of `project`.
pub(crate) fn write_roadmap(project: &Path, yaml: &str) {
    write_file(project, "docs/roadmaps/roadmap.yaml", yaml);
}

/// A fresh project with `yaml` as its roadmap.
pub(crate) fn project_with_roadmap(yaml: &str) -> TempDir {
    let project = TempDir::new().expect("tempdir");
    write_roadmap(project.path(), yaml);
    project
}

/// A project with `TWO_TICKETS` as its roadmap, and with a folder for entries on request.
pub(crate) fn project_with_two_tickets(with_entries: bool) -> (TempDir, PathBuf) {
    let project = project_with_roadmap(TWO_TICKETS);
    let roadmap = roadmap_path(project.path());
    if with_entries {
        std::fs::create_dir_all(roadmap.with_file_name("entries")).expect("mkdir entries");
    }
    (project, roadmap)
}

pub(crate) async fn add_ticket(project: &Path, title: &str) -> anyhow::Result<()> {
    crate::cli::handlers::work_handlers::add_ticket_row(
        title.to_string(),
        None,
        WorkPriority::Medium,
        None,
        Some(project.to_path_buf()),
        false,
        None,
        None,
        None,
        true, // --sequential-id: these tests exist to pin the allocator itself
        None, // no epic: these tests pin the row writer, not the FLOW-03 gate
    )
    .await
}

pub(crate) async fn edit_title(project: &Path, id: &str, title: &str) -> anyhow::Result<()> {
    crate::cli::handlers::work_handlers::handle_work_edit(
        id.to_string(),
        Some(title.to_string()),
        None,
        None,
        None,
        None,
        Some(project.to_path_buf()),
        None,
        vec![],
        None,
    )
    .await
}

/// The 1-based line number of the `nth` (0-based) line reading exactly
/// `needle`. Computed from the fixture rather than written down, so editing a
/// fixture cannot silently make an assertion vacuous.
pub(crate) fn line_of_nth_occurrence(text: &str, needle: &str, nth: usize) -> usize {
    let hits: Vec<usize> = text
        .lines()
        .enumerate()
        .filter(|(_, line)| line.trim() == needle)
        .map(|(index, _)| index + 1)
        .collect();
    assert!(
        hits.len() > nth,
        "fixture must contain at least {} lines {needle:?}, found {hits:?}",
        nth + 1
    );
    hits[nth]
}
