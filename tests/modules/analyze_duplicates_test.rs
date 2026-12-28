//! `pmat analyze duplicates` on the real binary (#2779).

use serde_json::Value;

const TALLY: &str = "\
pub fn tally(values: &[i64], limit: i64) -> i64 {
    let mut total = 0;
    for value in values.iter().map(parse_a) {
        if value > limit {
            total += value * 3;
        } else {
            total -= value / 2;
        }
    }
    report(\"total\", total);
    total
}
";

fn blocks(report: &Value, key: &str) -> Vec<Vec<String>> {
    let names = |block: &Value| {
        let places = block["locations"].as_array().expect("places").iter();
        let name = |place: &Value| place["name"].as_str().expect("a name").to_string();
        places.map(name).collect()
    };
    let blocks = report[key].as_array().expect("a list").iter();
    blocks.map(names).collect()
}

/// The ticket: a copy, a renamed copy and a copy with two more lines are found as whole functions,
/// and functions that call something else are not copies.
#[test]
fn planted_copies_are_found_and_look_alikes_are_not() {
    let project = tempfile::tempdir().expect("a folder");
    let write = |name: &str, source: &str| {
        std::fs::write(project.path().join(name), source).expect("write");
    };
    write("a.rs", TALLY);
    write("b.rs", TALLY);
    let renamed = TALLY.replace("total", "sum").replace("tally", "count");
    write("c.rs", &renamed.replace("* 3", "* 9"));
    let longer = TALLY.replace("tally", "longer").replace(
        "    report(",
        "    total += 1;\n    check(total);\n    report(",
    );
    write("d.rs", &longer);
    let other = TALLY.replace("tally", "other");
    write("e.rs", &other.replace("parse_a", "parse_b"));

    let mut command = super::pmat_cmd::pmat();
    command.args(["analyze", "duplicates", "--format", "json", "--path"]);
    let output = command.arg(project.path()).output().expect("pmat runs");
    assert!(output.status.success());
    let report: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(
        blocks(&report, "duplicate_blocks"),
        [["tally", "tally", "count"]]
    );
    assert_eq!(report["renamed_duplicates"], 1);
    let similar = blocks(&report, "similar_blocks").concat();
    assert!(similar.contains(&"longer".to_string()), "{similar:?}");
    assert_eq!(report["duplicate_blocks"][0]["lines"], 12);
}
