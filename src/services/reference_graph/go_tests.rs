//! Each case is a small module with a program in `main.go`.
//!
//! A case names what has to be dead and what has to be uncertain. All other definitions have to
//! count as used.

use super::go_project::analyze;
use super::project::{Finding, Report};
use tempfile::TempDir;

/// Write `text`, which holds files behind lines such as `=== main.go`, and analyze it.
fn report_of(text: &str) -> (TempDir, Report) {
    let dir = TempDir::new().expect("a directory");
    let write = |name: &str, text: &str| {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
        std::fs::write(path, text).expect("a file");
    };
    write("go.mod", "module example.com/app\n");
    for file in text.split("=== ").skip(1) {
        let (name, text) = file.split_once('\n').expect("a file name");
        write(name.trim(), text);
    }
    let report = analyze(dir.path());
    (dir, report)
}

fn names(findings: &[Finding]) -> Vec<&str> {
    let mut names: Vec<&str> = findings.iter().map(|f| f.name.as_str()).collect();
    names.sort_unstable();
    names
}

/// The case, and beside it a function that is dead in every project.
fn check(case: &str, text: &str, dead: &[&str], uncertain: &[&str]) {
    let planted = "=== internal/planted/planted.go\npackage planted\nfunc planted() {}\n";
    let (_dir, report) = report_of(&format!("{text}{planted}"));
    let mut expected: Vec<&str> = dead.iter().copied().chain(["planted"]).collect();
    expected.sort_unstable();
    assert_eq!(names(&report.dead), expected, "dead in the case: {case}");
    let mut expected = uncertain.to_vec();
    expected.sort_unstable();
    let found = names(&report.uncertain);
    assert_eq!(found, expected, "uncertain in the case: {case}");
}

fn reason(findings: &[Finding], name: &str) -> String {
    let found = findings.iter().find(|finding| finding.name == name);
    found.expect("a finding with this name").reason.clone()
}

#[test]
fn finds_dead_code_and_says_why() {
    let (dir, report) = report_of(
        "=== main.go
package main

import \"example.com/app/internal/shape\"

func main() {
\tshape.New().Area()
\tbeside()
}

func alone() { chained() }

func chained() {}
=== beside.go
package main

func beside() {}
=== internal/shape/shape.go
package shape

type Shape struct{}

func New() *Shape { return &Shape{} }

func (s *Shape) Area() int { return 1 }

func (s *Shape) lost() int { return 1 }

func Forgotten() {}

func Checked() {}

type unused struct{}

func beside() {}
=== internal/shape/shape_test.go
package shape

import \"testing\"

func TestIt(t *testing.T) { Checked() }
",
    );
    let dead = [
        "Checked",
        "Forgotten",
        "alone",
        "beside",
        "chained",
        "lost",
        "unused",
    ];
    assert_eq!(names(&report.dead), dead);
    assert_eq!(names(&report.uncertain), [""; 0]);
    assert_eq!(reason(&report.dead, "alone"), "No code uses it");
    assert_eq!(reason(&report.dead, "Checked"), "Only tests use it");
    let chained = reason(&report.dead, "chained");
    assert_eq!(chained, "Only `alone` uses it, which is unused");
    let beside = report.dead.iter().find(|f| f.name == "beside");
    let beside = beside.expect("a finding");
    assert_eq!(beside.path, dir.path().join("internal/shape/shape.go"));
}

#[test]
fn does_not_call_dead_what_other_code_can_call() {
    let cases: &[(&str, &str, &[&str], &[&str])] = &[
        (
            "interfaces, of the project and of others",
            "=== main.go
package main

type walker interface{ walk() }

type dog struct{}

func (d dog) walk() {}
func (d dog) String() string { return \"\" }
func (d dog) hide() {}

func main() { var w walker = dog{}; _ = w }
",
            &["hide"],
            &["String"],
        ),
        (
            "a function as a value, a type parameter and an embedded type",
            "=== main.go
package main

type number interface{ ~int }
type base struct{}
type outer struct {
\tbase
\tmore *extra
}
type extra struct{}

func sum[T number](a T) T { return a }
func handler() {}
func onStart() {}

var table = map[string]func(){\"a\": handler}
var _ = outer{}

func init() { sum(1); f := onStart; f() }
func main() {}
",
            &[],
            &[],
        ),
        (
            "names for C, for assembly and for the linker",
            "=== main.go
package main

import \"C\"

//export goCallback
func goCallback() {}

//go:linkname runtimeNow time.now
func runtimeNow() int64

func main() {}
=== internal/fast/fast.go
package fast

func fallback() {}
func lost() {}
=== internal/fast/fast_amd64.s
TEXT ·add(SB)
\tCALL ·fallback(SB)
",
            &["lost"],
            &["fallback"],
        ),
        (
            "a package that other modules can import",
            "=== main.go
package main

func main() {}
func Exported() {}
=== client/client.go
package client

type Client struct{}

func (c *Client) Get() { c.send() }
func (c *Client) send() {}
func NewClient() *Client { return nil }
func alone() {}
",
            &["Exported", "alone"],
            &["Client", "NewClient", "Get", "send"],
        ),
        (
            "a type that a tool reads",
            "=== main.go
package main

// The answer.
// swagger:response answer
type answer struct{}

func main() {}
",
            &[],
            &["answer"],
        ),
        (
            "helpers of tests, generated code and examples",
            "=== main.go
package main

func main() {}
=== internal/testutil/util.go
package testutil

func Helper() {}
=== internal/a/a_test.go
package a

import \"example.com/app/internal/testutil\"

func TestA() { testutil.Helper() }
=== internal/a/gen.go
// Code generated by tool. DO NOT EDIT.
package a

func made() { ours() }
=== internal/a/a.go
package a

func ours() {}
",
            &[],
            &[],
        ),
    ];
    for (case, text, dead, uncertain) in cases {
        check(case, text, dead, uncertain);
    }
}

#[test]
fn a_module_without_a_program_offers_its_exported_names() {
    let text = "=== lib.go
package lib

func Offered() {}
func alone() {}
=== internal/deep/deep.go
package deep

func Closed() {}
";
    check("a library", text, &["Closed", "alone"], &[]);
}
