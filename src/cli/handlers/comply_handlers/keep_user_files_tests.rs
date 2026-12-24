//! GH-2710: `comply init` and `comply migrate` keep what the user wrote.
use super::{handle_init, handle_migrate, load_or_create_project_config, PMAT_VERSION};
use std::path::Path;

/// A project that pmat 1.0.0 configured, with the user's own section in `project.toml`.
fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir(dir.path().join(".pmat")).expect(".pmat");
    let toml = format!("[pmat]\nversion = \"1.0.0\"\nauto_update = false\n{OWN}");
    write(dir.path(), ".pmat/project.toml", &toml);
    dir
}

const OWN: &str = "\n# Ours\n[my_tool]\nkey = 1\n";

fn read(dir: &Path, name: &str) -> String {
    std::fs::read_to_string(dir.join(name)).expect(name)
}

fn write(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).expect(name);
}

#[tokio::test]
async fn init_force_replaces_only_the_configuration_and_saves_it() {
    let tmp = project();
    let d = tmp.path();
    let own = [
        ("CLAUDE.md", "# My rules\n"),
        (".pmat.yaml", "mine: true\n"),
    ];
    for (name, text) in own {
        write(d, name, text);
    }
    let former = read(d, ".pmat/project.toml");

    handle_init(d, true).await.expect("init");

    for (name, text) in own {
        assert_eq!(read(d, name), text);
    }
    assert_eq!(read(d, ".pmat/backup/1/project.toml"), former);
}

#[tokio::test]
async fn migrate_keeps_the_users_section_and_every_backup() {
    let tmp = project();
    let d = tmp.path();
    let first = read(d, ".pmat/project.toml");
    for backup in ["1", "2"] {
        let before = read(d, ".pmat/project.toml");
        handle_migrate(d, None, false, false, true)
            .await
            .expect("migrate");

        let saved = format!(".pmat/backup/{backup}/project.toml");
        assert_eq!(read(d, &saved), before);
        let now = read(d, ".pmat/project.toml");
        assert!(now.contains(OWN), "the user's own section is gone: {now}");
    }
    assert_eq!(read(d, ".pmat/backup/1/project.toml"), first);
    let config = load_or_create_project_config(d).expect("config");
    assert_eq!(config.pmat.version, PMAT_VERSION);
}

/// The failure was printed, and the command still succeeded.
#[tokio::test]
async fn a_failed_migration_step_is_an_error() {
    let tmp = project();
    std::fs::create_dir(tmp.path().join(".gitignore")).expect("a folder instead of the file");
    let result = handle_migrate(tmp.path(), None, false, true, true).await;
    assert!(result.is_err());
}
