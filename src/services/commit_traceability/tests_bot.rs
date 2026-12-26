//! Falsification suite for the PMAT-1356 exemption: a commit a GitHub app
//! (dependabot) authored cannot carry a `Pmat-Ticket:` trailer, so its
//! ABSENCE is excused — but only when GitHub itself signed the commit.
//!
//! The signing key is a throwaway one minted per test and passed in as the
//! trust anchor; production pins GitHub's web-flow key ([`GITHUB_WEB_FLOW`]).
//! Every arm that must stay RED is here beside the one that turns green, so
//! the exemption cannot widen into "nothing is judged".

use super::{measure_against_trusting, Trust, Violation, GITHUB_WEB_FLOW, ROADMAP_PATH};
use std::path::{Path, PathBuf};
use std::process::Command;

const ROADMAP: &str = r#"roadmap_version: "1.0"
github_enabled: false
github_repo: null
roadmap:
  - id: PMAT-001
    title: planned work
    status: planned
"#;

const BOT_EMAIL: &str = "49699333+dependabot[bot]@users.noreply.github.com";
const HUMAN_EMAIL: &str = "someone@example.invalid";

struct Fixture {
    repo: tempfile::TempDir,
    gnupg: tempfile::TempDir,
    /// Fingerprint of the throwaway key the fixture signs with.
    fpr: String,
    /// Its armored public key.
    armored: String,
}

fn run(cmd: &mut Command) -> String {
    let out = cmd.env("LC_ALL", "C").output().expect("spawns");
    assert!(
        out.status.success(),
        "{:?} failed: {}",
        cmd,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn gpg(home: &Path) -> Command {
    let mut c = Command::new("gpg");
    c.env("GNUPGHOME", home).args(["--batch", "--quiet"]);
    c
}

/// A minted signing key in its own GNUPGHOME.
fn mint_key(home: &Path, uid: &str) -> (String, String) {
    run(gpg(home).args([
        "--pinentry-mode",
        "loopback",
        "--passphrase",
        "",
        "--quick-gen-key",
        uid,
        "ed25519",
        "sign",
        "never",
    ]));
    let listing = run(gpg(home).args(["--with-colons", "--list-secret-keys", uid]));
    let fpr = listing
        .lines()
        .find_map(|l| l.strip_prefix("fpr:"))
        .and_then(|l| l.split(':').find(|f| !f.is_empty()))
        .expect("fingerprint")
        .to_string();
    let armored = run(gpg(home).args(["--armor", "--export", &fpr]));
    (fpr, armored)
}

fn git(f: &Fixture, args: &[&str]) -> String {
    run(Command::new("git")
        .arg("-C")
        .arg(f.repo.path())
        .env("GNUPGHOME", f.gnupg.path())
        .args([
            "-c",
            "user.name=cb2113",
            "-c",
            "user.email=cb2113@example.invalid",
        ])
        .args(["-c", "commit.gpgsign=false", "-c", "gpg.program=gpg"])
        .args(["-c", "gpg.format=openpgp"])
        .args(args))
}

fn fixture() -> Fixture {
    let repo = tempfile::tempdir().expect("tempdir");
    let gnupg = tempfile::tempdir().expect("tempdir");
    let (fpr, armored) = mint_key(gnupg.path(), "fixture-signer <signer@example.invalid>");
    let f = Fixture {
        repo,
        gnupg,
        fpr,
        armored,
    };
    git(&f, &["init", "-q", "-b", "master"]);
    let rm: PathBuf = f.repo.path().join(ROADMAP_PATH);
    std::fs::create_dir_all(rm.parent().expect("parent")).expect("mkdir");
    std::fs::write(&rm, ROADMAP).expect("write roadmap");
    git(&f, &["add", "."]);
    git(&f, &["commit", "-q", "-m", "roadmap"]);
    git(&f, &["switch", "-q", "-c", "feature"]);
    f
}

/// An empty commit authored by `email`, signed with the fixture key when
/// `signed`, with an optional trailer paragraph.
fn commit(f: &Fixture, email: &str, signed: bool, trailer: Option<&str>) -> String {
    let author = format!("--author=author <{email}>");
    let key = format!("-S{}", f.fpr);
    let mut args = vec![
        "commit",
        "-q",
        "--allow-empty",
        author.as_str(),
        "-m",
        "deps: bump x",
    ];
    if signed {
        args.push(key.as_str());
    }
    if let Some(t) = trailer {
        args.extend(["-m", t]);
    }
    git(f, &args);
    git(f, &["rev-parse", "HEAD"])
}

fn trusting<'a>(f: &'a Fixture, fprs: &'a [&'a str]) -> Trust<'a> {
    Trust {
        armored_keys: &f.armored,
        fingerprints: fprs,
    }
}

// ── control: the arm that turns green ───────────────────────────────────────

#[test]
fn an_untrailered_app_commit_signed_by_the_trusted_key_is_exempt_and_counted() {
    let f = fixture();
    commit(&f, BOT_EMAIL, true, None);
    let m = measure_against_trusting(f.repo.path(), None, &trusting(&f, &[f.fpr.as_str()]))
        .expect("measured");
    assert_eq!((m.commits, m.trailered, m.exempt), (1, 0, 1), "{m:?}");
    assert!(m.findings.is_empty(), "{:?}", m.findings);
    assert!(m.clean());
}

// ── the arms that must stay RED ─────────────────────────────────────────────

#[test]
fn an_app_author_with_no_signature_is_not_exempt() {
    // `git commit --author='dependabot[bot] <…>'` is free; the signature is not.
    let f = fixture();
    let bad = commit(&f, BOT_EMAIL, false, None);
    let m = measure_against_trusting(f.repo.path(), None, &trusting(&f, &[f.fpr.as_str()]))
        .expect("measured");
    assert_eq!(m.exempt, 0, "{m:?}");
    assert_eq!(m.findings.len(), 1, "{:?}", m.findings);
    assert_eq!(m.findings[0].hash, bad);
    assert_eq!(m.findings[0].violation, Violation::NoTrailer);
}

#[test]
fn a_human_author_signed_by_the_trusted_key_is_not_exempt() {
    // GitHub signs web-UI commits by people with the same key; a person can
    // add a trailer, so only an app author is excused.
    let f = fixture();
    commit(&f, HUMAN_EMAIL, true, None);
    let m = measure_against_trusting(f.repo.path(), None, &trusting(&f, &[f.fpr.as_str()]))
        .expect("measured");
    assert_eq!(m.exempt, 0, "{m:?}");
    assert_eq!(m.findings[0].violation, Violation::NoTrailer);
}

#[test]
fn an_app_commit_signed_by_an_untrusted_key_is_not_exempt() {
    let f = fixture();
    commit(&f, BOT_EMAIL, true, None);
    let other = tempfile::tempdir().expect("tempdir");
    let (fpr, armored) = mint_key(other.path(), "someone-else <else@example.invalid>");
    let trust = Trust {
        armored_keys: &armored,
        fingerprints: &[fpr.as_str()],
    };
    let m = measure_against_trusting(f.repo.path(), None, &trust).expect("measured");
    assert_eq!(m.exempt, 0, "{m:?}");
    assert_eq!(m.findings[0].violation, Violation::NoTrailer);
}

#[test]
fn a_key_in_the_keyring_but_not_pinned_is_not_trusted() {
    let f = fixture();
    commit(&f, BOT_EMAIL, true, None);
    let pinned_elsewhere = ["0000000000000000000000000000000000000000"];
    let trust = Trust {
        armored_keys: &f.armored,
        fingerprints: &pinned_elsewhere,
    };
    let m = measure_against_trusting(f.repo.path(), None, &trust).expect("measured");
    assert_eq!(m.exempt, 0, "{m:?}");
    assert_eq!(m.findings.len(), 1, "{:?}", m.findings);
}

#[test]
fn only_the_absence_is_excused_a_bad_trailer_on_an_app_commit_is_still_judged() {
    let f = fixture();
    commit(&f, BOT_EMAIL, true, Some("Pmat-Ticket: PMAT-999"));
    let m = measure_against_trusting(f.repo.path(), None, &trusting(&f, &[f.fpr.as_str()]))
        .expect("measured");
    assert_eq!(m.exempt, 0, "{m:?}");
    assert_eq!(
        m.findings[0].violation,
        Violation::UnknownTicket("PMAT-999".into())
    );
}

#[test]
fn an_exempt_app_commit_does_not_excuse_a_human_one_in_the_same_range() {
    let f = fixture();
    commit(&f, BOT_EMAIL, true, None);
    let human = commit(&f, HUMAN_EMAIL, false, None);
    let m = measure_against_trusting(f.repo.path(), None, &trusting(&f, &[f.fpr.as_str()]))
        .expect("measured");
    assert_eq!((m.commits, m.exempt), (2, 1), "{m:?}");
    assert_eq!(m.findings.len(), 1, "{:?}", m.findings);
    assert_eq!(m.findings[0].hash, human);
    assert!(!m.clean());
}

#[test]
fn an_unimportable_trust_anchor_exempts_nothing() {
    let f = fixture();
    commit(&f, BOT_EMAIL, true, None);
    let trust = Trust {
        armored_keys: "not a key",
        fingerprints: &[f.fpr.as_str()],
    };
    let m = measure_against_trusting(f.repo.path(), None, &trust).expect("measured");
    assert_eq!(m.exempt, 0, "{m:?}");
    assert_eq!(m.findings.len(), 1, "{:?}", m.findings);
}

/// GH-2704: the agent of an import outlived a pmat that was killed.
#[test]
fn an_import_starts_no_agent() {
    let f = fixture();
    let trust = Trust {
        armored_keys: &f.armored,
        fingerprints: &[f.fpr.as_str()],
    };
    let ring = super::trust::Keyring::import(&trust).expect("the key is imported");
    let left: Vec<_> = std::fs::read_dir(&ring.home)
        .expect("home")
        .flatten()
        .collect();
    let sockets = left
        .iter()
        .filter(|e| e.file_name().to_string_lossy().starts_with("S."));
    assert_eq!(sockets.count(), 0, "a program listens in {left:?}");
}

// ── the production anchor ───────────────────────────────────────────────────

#[test]
fn the_pinned_web_flow_fingerprint_is_in_the_vendored_key() {
    let home = tempfile::tempdir().expect("tempdir");
    let key = home.path().join("k.asc");
    std::fs::write(&key, GITHUB_WEB_FLOW.armored_keys).expect("write");
    run(gpg(home.path()).arg("--import").arg(&key));
    let listing = run(gpg(home.path()).args(["--with-colons", "--list-keys"]));
    for fpr in GITHUB_WEB_FLOW.fingerprints {
        assert!(
            listing
                .lines()
                .any(|l| l.starts_with("fpr:") && l.contains(fpr)),
            "pinned {fpr} is not in github-web-flow.asc:\n{listing}"
        );
    }
}

#[test]
fn only_app_noreply_addresses_count_as_app_authors() {
    use super::trust::is_app_noreply;
    assert!(is_app_noreply(BOT_EMAIL));
    assert!(is_app_noreply(
        "41898282+github-actions[bot]@users.noreply.github.com"
    ));
    for not_app in [
        HUMAN_EMAIL,
        "49699333+dependabot@users.noreply.github.com",
        "dependabot[bot]@users.noreply.github.com",
        "x+dependabot[bot]@users.noreply.github.com",
        "49699333+dependabot[bot]@users.noreply.github.com.evil",
        "49699333+[bot]@users.noreply.github.com",
        "",
    ] {
        assert!(!is_app_noreply(not_app), "{not_app}");
    }
}
