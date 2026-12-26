//! The hourly CB-2115 sweep, run from its own step scripts with stand-ins for `gh` and `pmat`.
//! A run that did not check is red, and a finding makes one ticket.

use crate::yaml::Value;
use std::{fs, path::Path, process::Command};

/// A roadmap, a ticket body with a person's lines around the marks, a release folder, and a `gh`
/// that logs each call, applies the filters it is asked for and runs the `--jq` it is given.
const SETUP: &str = r##"
mkdir -p bin release pack/p docs/roadmaps
echo roadmap > docs/roadmaps/roadmap.yaml
printf '%s\n' 'mine first' '<!-- sweep-begin -->' stale '<!-- sweep-end -->' 'mine too' > body
cat > bin/gh <<'GH'
#!/usr/bin/env bash
echo "gh $*" >> "$T/calls"
prev=''; expr=''; dir=''; state=open; label=''; by=''
for a in "$@"; do
  case "$prev" in
    --jq) expr="$a" ;; --dir) dir="$a" ;; --state) state="$a" ;; --label) label="$a" ;; --author) by="$a" ;;
  esac
  prev="$a"
done
case "$1 $2" in
  'release view') ls "$T/release" | jq -R '{name: .}' | jq -s '{assets: .}' | jq -r "$expr" ;;
  'release download') cp "$T"/release/* "$dir" ;;
  'issue list')
    [ ! -e "$T/refuse" ] || { echo 'HTTP 401: Bad credentials' >&2; exit 1; }
    jq --arg s "$state" --arg l "$label" --arg a "$by" 'map(select((.state == $s or $s == "all")
      and ($l == "" or .label == $l) and ($a == "" or .author == $a))
      | .createdAt = (now - .days * 86400 | todate))' "$T/tickets" | jq -r "$expr" ;;
  'issue view')
    case "$*" in
      *'--json body'*) cat "$T/body" ;;
      # As the real one: there is no ticket 0, and an empty file stands for a ticket it cannot read.
      *) [ "$3" != 0 ] && [ -s "$T/issue" ] &&
        jq 'def ago: if . then now - . * 60 | todate else null end;
          {createdAt: (.opened | ago), closedAt: (.closed | ago)}' "$T/issue" | jq -r "$expr" ;;
    esac ;;
esac
GH
chmod +x bin/gh
if [ -n "$PMAT_BODY" ]; then
  # It takes only the read-only question, and leaves the two files the real one may leave.
  printf '#!/usr/bin/env bash\n%s\n%s\n%s\n' '[ "$*" = "work sync --check-only --format json" ] || exit 9' \
    'mkdir -p "$HOME/.pmat"; touch "$HOME/.pmat/last_error.json" docs/roadmaps/roadmap.yaml.lock' \
    "$PMAT_BODY" > pack/p/pmat
  chmod +x pack/p/pmat
fi
name=x86_64-unknown-linux-musl.tar.gz
tar -czf release/$name -C pack p
cd release && sha256sum $name > $name.sha256
"##;

const CLEAN: &str = r#"echo '{"coherent":true,"findings":[]}'"#;

/// A `pmat` that answers with these findings, as the real one does: exit 1.
fn finds(findings: &str) -> String {
    format!(r#"echo '{{"coherent":false,"findings":[{findings}]}}'; exit 1"#)
}

fn bash(dir: &Path, script: &str, vars: &[(&str, &str)]) -> (bool, String) {
    let path = std::env::var("PATH").unwrap_or_default();
    let out = Command::new("bash")
        .args(["--noprofile", "--norc", "-eo", "pipefail", "-c", script])
        .current_dir(dir)
        .env_clear()
        .env("PATH", format!("{}/bin:{path}", dir.display()))
        .envs([("T", dir), ("RUNNER_TEMP", dir), ("HOME", dir)])
        .envs([("GITHUB_WORKSPACE", dir), ("GITHUB_ENV", &dir.join("env"))])
        .env("GITHUB_RUN_ID", "4242")
        .envs(vars.iter().copied())
        .output()
        .expect("bash runs");
    let said = [out.stdout, out.stderr].concat();
    (out.status.success(), String::from_utf8_lossy(&said).into())
}

/// The job as a runner runs it: step after step, and the first red step ends it.
/// Returns whether it ended green, what it said, and what it asked of `gh`.
fn night(prep: &str, tickets: &str, issue: &str, pmat: &str) -> (bool, String, String) {
    let tmp = tempfile::tempdir().expect("a temp folder");
    let dir = tmp.path();
    for (name, text) in [("tickets", tickets), ("issue", issue), ("env", "")] {
        fs::write(dir.join(name), text).expect("a fixture file is written");
    }
    let (ok, said) = bash(dir, SETUP, &[("PMAT_BODY", pmat)]);
    assert!(ok, "setup: {said}");
    let (ok, said) = bash(dir, prep, &[]);
    assert!(ok, "prep: {said}");
    let file = ".github/workflows/roadmap-orphan-sweep.yml";
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
    let workflow: Value =
        crate::yaml::from_str(&fs::read_to_string(file).expect("the workflow file is read"))
            .expect("the workflow is YAML");
    let job = &workflow["jobs"]["cb-2115"];
    // Hourly, one run at a time, on our own runner, allowed to write the ticket.
    let set = [
        &workflow["on"]["schedule"][0]["cron"],
        &workflow["concurrency"]["group"],
        &workflow["permissions"]["issues"],
        &job["runs-on"][0],
    ];
    let want = ["17 * * * *", "roadmap-orphan-sweep", "write", "self-hosted"];
    assert_eq!(set.map(|v| v.as_str()), want.map(Some));
    // The checkout leaves no token behind on our own runner.
    assert_eq!(job["steps"][1]["with"]["persist-credentials"], false);
    let (mut green, mut log) = (true, String::new());
    for step in job["steps"].as_array().expect("a list of steps") {
        // A step that may be skipped, or may fail and pass, is a check that reads green.
        for part in [job, step] {
            assert!(part.get("if").is_none() && part.get("continue-on-error").is_none());
        }
        let Some(script) = step.get("run").and_then(Value::as_str) else {
            continue;
        };
        assert!(!script.contains("${{"), "a runner's value: {script}");
        let env = fs::read_to_string(dir.join("env")).expect("the env file is there");
        let env: Vec<_> = env.lines().filter_map(|l| l.split_once('=')).collect();
        let (ok, said) = bash(dir, script, &env);
        log += &said;
        green = ok;
        if !ok {
            break;
        }
    }
    let left = [".pmat/last_error.json", "docs/roadmaps/roadmap.yaml.lock"];
    assert!(left.iter().all(|f| !dir.join(f).exists()), "left behind");
    let calls = fs::read_to_string(dir.join("calls")).unwrap_or_default();
    (green, log, calls)
}

#[test]
#[rustfmt::skip] // one planted night per line
fn each_planted_night_ends_as_it_should() {
    let ticket = |n: u16, days: u8, state: &str, label: &str, by: &str|
        format!(r#"{{"number":{n},"days":{days},"state":"{state}","label":"{label}","author":"{by}"}}"#);
    let bot = "app/github-actions";
    let sweep = |days| format!("[{}]", ticket(9, days, "open", "lab-sweep", bot));
    // #2076 with its label taken off, a closed sweep ticket, a person's ticket: none is the sweep's.
    let others = format!("[{},{},{}]", ticket(2076, 22, "open", "triaged", bot),
        ticket(8, 22, "closed", "lab-sweep", bot), ticket(7, 0, "open", "lab-sweep", "someone"));
    let (none, others, six, eight, now) = ("[]", others.as_str(), sweep(6), sweep(8), sweep(0));
    // Minutes since the found ticket was opened or closed.
    let (old, young, hours) = (r#"{"opened":9000}"#, r#"{"opened":30}"#, r#"{"opened":120}"#);
    let closed = r#"{"opened":9000,"closed":30}"#;
    let orphan = finds(r#"{"class":"ORPHAN-GITHUB","number":7}"#);
    let gone = finds(r#"{"class":"ORPHAN-ROADMAP","id":"GH-8","github_issue":8,"reason":"issue-closed"}"#);
    let unnumbered = finds(r#"{"class":"ORPHAN-ROADMAP","id":"GH-8","github_issue":null,"reason":"no-issue"}"#);
    let apart = finds(r#"{"class":"DRIFT","id":"GH-5","number":5,"field":"title"},{"class":"COLLISION","number":3,"ids":["GH-3","GH-4"]}"#);
    let (orphan, gone, unnumbered, apart) = (orphan.as_str(), gone.as_str(), unnumbered.as_str(), apart.as_str());
    let twice = format!("{CLEAN}; {CLEAN}");
    let at_odds = r#"echo '{"coherent":true,"findings":[{"class":"DRIFT"}]}'"#;
    let wrong_sum = "printf '%064d  %s\\n' 0 x86_64-unknown-linux-musl.tar.gz > release/x86_64-unknown-linux-musl.tar.gz.sha256";
    // night, prepared, open tickets, the ticket found, pmat, ends green, says, writes
    for (night_of, prep, tickets, found, pmat, green, says, writes) in [
        ("stopped after 8 days", "", eight.as_str(), old, CLEAN, false, "STOPPED, nothing was checked: ticket #9", ""),
        ("6 days open", "", &six, old, CLEAN, true, "CB-2115 checked: no orphan", ""),
        ("others' tickets", "", others, old, CLEAN, true, "CB-2115 checked: no orphan", ""),
        ("login refused", "touch refuse", none, old, CLEAN, false, "HTTP 401", ""),
        ("no roadmap", "rm docs/roadmaps/roadmap.yaml", none, old, CLEAN, false, "is missing or empty", ""),
        ("empty roadmap", ": > docs/roadmaps/roadmap.yaml", none, old, CLEAN, false, "is missing or empty", ""),
        ("no release files", "rm release/*", none, old, CLEAN, false, "not measured, the release has no files yet", ""),
        ("wrong checksum", wrong_sum, none, old, CLEAN, false, "FAILED", ""),
        ("no pmat", "", none, old, "", false, "no verdict (exit 127)", ""),
        ("empty answer", "", none, old, "exit 0", false, "no verdict (exit 0)", ""),
        ("two answers", "", none, old, &twice, false, "no verdict (exit 0)", ""),
        ("yes with findings", "", none, old, at_odds, false, "no verdict (exit 0)", ""),
        ("yes with exit 1", "", none, old, r#"echo '{"coherent":true,"findings":[]}'; exit 1"#, false, "no verdict (exit 1)", ""),
        ("one orphan, 2 hours old", "", none, hours, orphan, false, "ORPHAN-GITHUB #7", "issue create"),
        ("orphan, others' tickets", "", others, old, orphan, false, "ORPHAN-GITHUB #7", "issue create"),
        ("ticket open", "", &now, old, orphan, false, "ORPHAN-GITHUB #7", "issue edit 9"),
        ("no marks yet", "printf 'mine first\\nmine too\\n' > body", &now, old, orphan, false, "ORPHAN-GITHUB #7", "issue edit 9"),
        ("just opened", "", none, young, orphan, false, "ORPHAN-GITHUB #7", ""),
        ("just closed", "", none, closed, gone, false, "ORPHAN-ROADMAP GH-8 #8 issue-closed", ""),
        ("no ticket to read", "", none, "", unnumbered, false, "ORPHAN-ROADMAP GH-8 no-issue", "issue create"),
        ("drift does not wait", "", none, young, apart, false, "DRIFT GH-5 #5 title\n    COLLISION GH-3 GH-4 #3", "issue create"),
    ] {
        let (ok, said, calls) = night(prep, tickets, found, pmat);
        assert!(ok == green && said.contains(says), "{night_of}: green={ok}\n{said}");
        // Every call of `gh` that is not a read is a write: at most one, and the expected one.
        let reads = ["release view", "release download", "issue list", "issue view"];
        let wrote: Vec<_> = calls.lines().filter_map(|l| l.strip_prefix("gh "))
            .filter(|c| !reads.iter().any(|r| c.starts_with(r))).filter_map(|c| c.split(" --").next()).collect();
        assert_eq!(wrote.join("; "), writes, "{night_of}: {calls}");
        // What is written names each finding and links the run.
        assert!(writes.is_empty() || (calls.contains(says) && calls.contains("runs/4242")), "{night_of}: {calls}");
        // The sweep's own ticket is not the next orphan.
        let made = ["issue create --title CB-2115", "--label lab-sweep --label no-roadmap"];
        assert!(writes != "issue create" || made.iter().all(|m| calls.contains(m)), "{night_of}: {calls}");
        // A rewrite keeps what a person wrote, and holds one marked part, the new one.
        let kept = calls.contains("mine first") && calls.contains("mine too") && !calls.contains("stale");
        let once = calls.matches("<!-- sweep-begin -->").count() == 1;
        assert!(writes != "issue edit 9" || (kept && once), "{night_of}: {calls}");
    }
}
