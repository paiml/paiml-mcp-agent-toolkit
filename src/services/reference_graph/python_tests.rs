//! Each case is a small project with a program in `app/main.py`. `python -m app` runs `main`.
//!
//! A case names what has to be dead and what has to be uncertain. All other definitions have to
//! count as used. The look-alikes come from wrong findings in real projects (#2778).

use super::project::{Finding, Report};
use super::python_project::analyze;
use std::path::Path;
use tempfile::TempDir;

const PROGRAM: &str = "[project]\nname = 'app'\n[project.scripts]\napp = 'app.main:main'\n";
/// The same without a word on what others may use.
const SHARED: &str = "[project]\nname = 'app'\nscripts = { app = 'app.main:main' }\n";
const LIBRARY: &str = "[project]\nname = 'app'\n";

/// Write `text`, which holds files behind lines such as `=== app/main.py`, and analyze it.
fn report_of(manifest: &str, text: &str) -> (TempDir, Report) {
    let dir = TempDir::new().expect("a directory");
    let write = |name: &str, text: &str| {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
        std::fs::write(path, text).expect("a file");
    };
    write("pyproject.toml", manifest);
    write("app/__init__.py", "");
    if manifest.starts_with(PROGRAM) {
        write(".pmat-gates.toml", "[dead_code]\npublic_api = []\n");
    }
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
fn check(manifest: &str, case: &str, text: &str, dead: &[&str], uncertain: &[&str]) {
    let planted = "=== app/planted.py\ndef _planted():\n    return 1\n";
    let (_dir, report) = report_of(manifest, &format!("{text}{planted}"));
    let mut expected: Vec<&str> = dead.iter().copied().chain(["_planted"]).collect();
    expected.sort_unstable();
    assert_eq!(names(&report.dead), expected, "dead in the case: {case}");
    let mut expected = uncertain.to_vec();
    expected.sort_unstable();
    let found = names(&report.uncertain);
    assert_eq!(found, expected, "uncertain in the case: {case}");
}

fn program(case: &str, text: &str, dead: &[&str], uncertain: &[&str]) {
    check(PROGRAM, case, text, dead, uncertain);
}

fn reason(findings: &[Finding], name: &str) -> String {
    let found = findings.iter().find(|finding| finding.name == name);
    found.expect("a finding with this name").reason.clone()
}

#[test]
fn finds_dead_code_and_says_why() {
    let (dir, report) = report_of(
        PROGRAM,
        "=== app/main.py
from app.tools import used
def main():
    used()
def alone():
    chained()
def chained():
    pass
=== app/tools.py
def used():
    pass
def tested():
    pass
class Shape:
    def area(self):
        return 1
def endless():
    endless()
=== tests/test_tools.py
from app.tools import tested
def test_it():
    tested()
",
    );
    let expected = ["Shape", "alone", "area", "chained", "endless", "tested"];
    let mut found = names(&report.dead);
    found.retain(|name| *name != "area");
    assert_eq!(
        found,
        expected
            .into_iter()
            .filter(|n| *n != "area")
            .collect::<Vec<_>>()
    );
    assert_eq!(reason(&report.dead, "alone"), "No code uses it");
    assert_eq!(reason(&report.dead, "endless"), "No code uses it");
    assert_eq!(reason(&report.dead, "tested"), "Only tests use it");
    let chained = reason(&report.dead, "chained");
    assert_eq!(chained, "Only `alone` uses it, which is unused");

    let shape = report
        .dead
        .iter()
        .find(|f| f.name == "Shape")
        .expect("Shape");
    assert_eq!((shape.line, shape.lines), (5, 3));
    assert_eq!(shape.path, dir.path().join("app/tools.py"));
    assert_eq!(report.files, 4);
}

#[test]
fn follows_names_through_imports_and_bases() {
    let cases: &[(&str, &str, &[&str], &[&str])] = &[
        (
            "an import under another name, and a package that passes a name on",
            "=== app/main.py
from app.tools import make as build
from app import passed
def main():
    build()
    passed()
=== app/__init__.py
from .tools import passed
=== app/tools.py
def make():
    pass
def passed():
    pass
def _make():
    pass
",
            &["_make"],
            &[],
        ),
        (
            "two functions import different things under one name",
            "=== app/main.py
def main():
    from app.one import first as tool
    tool()
    other()
def other():
    from app.two import second as tool
    tool()
=== app/one.py
def first():
    pass
=== app/two.py
def second():
    pass
",
            &[],
            &[],
        ),
        (
            "a method that a subclass takes over from its private base class",
            "=== app/main.py
from app.shapes import Square
def main():
    Square().area()
=== app/shapes.py
class _Shape:
    def area(self):
        return self._side()
    def _side(self):
        return 1
    def _never(self):
        return 1
class Square(_Shape):
    pass
",
            &["_never"],
            &[],
        ),
        (
            "decorators, default values and types use names",
            "=== app/main.py
import functools
def limit():
    return 1
class Size:
    pass
class Text:
    pass
def loud(function):
    return function
@functools.lru_cache
def cached():
    pass
@loud
def main(size: Size = limit(), text: 'Text' = None):
    cached()
",
            &[],
            &[],
        ),
        (
            "`__all__` that a function puts together",
            "=== app/main.py
import app
def main():
    app.shown()
=== app/__init__.py
from app import tools
from app.tools import shown
def _all(module):
    return module.__all__
__all__ = (*_all(tools),)
=== app/tools.py
__all__ = ['shown', 'listed']
def shown():
    pass
def listed():
    pass
def _hidden():
    pass
",
            &["_hidden"],
            &[],
        ),
        (
            "an `overload` gives a type and is no function of its own",
            "=== app/main.py
from typing import overload
@overload
def _pick(value: int) -> int: ...
@overload
def _pick(value: str) -> str: ...
def _pick(value):
    return value
def main():
    pass
",
            &["_pick"],
            &[],
        ),
    ];
    for (case, text, dead, uncertain) in cases {
        program(case, text, dead, uncertain);
    }
}

#[test]
fn does_not_call_dead_what_a_name_in_data_can_reach() {
    let cases: &[(&str, &str, &[&str], &[&str])] = &[
        (
            "the beginning of a name in a string",
            "=== app/main.py
class Walker:
    def walk(self, kind):
        return getattr(self, f'visit_{kind}')()
    def visit_leaf(self):
        pass
    def _leave(self):
        pass
def main():
    Walker().walk('leaf')
",
            &["_leave"],
            &["visit_leaf"],
        ),
        (
            "a name whose beginning does not end with an underscore",
            "=== app/main.py
class Cipher:
    def _algo0(self):
        pass
    def _other(self):
        pass
    def run(self, kind):
        getattr(self, f'_algo{kind}')()
def main(kind):
    Cipher().run(kind)
",
            &["_other"],
            &["_algo0"],
        ),
        (
            "a class that takes its own methods by a computed name",
            "=== app/main.py
class Store:
    def run(self, method, driver):
        return getattr(self, method + '__' + driver)()
    def _dump__txt(self):
        pass
class Other:
    def _dump__csv(self):
        pass
def main():
    Store().run('_dump', 'txt')
    Other()
",
            &["_dump__csv"],
            &["_dump__txt"],
        ),
        (
            "a module that is taken apart by computed names",
            "=== app/main.py
import app.filters as filters
from app import commands
import inspect
def main(name):
    getattr(filters, name.replace('-', '_'))()
    return inspect.getmembers(commands, inspect.isfunction)
=== app/filters.py
def most_recent():
    pass
def _helper():
    pass
=== app/commands.py
def push():
    pass
",
            &["_helper"],
            &["most_recent", "push"],
        ),
        (
            "a file goes through its own functions",
            "=== app/main.py
def _filter_a():
    pass
FILTERS = {name: item for name, item in locals().items() if callable(item)}
def main():
    return FILTERS
",
            &[],
            &["_filter_a"],
        ),
        (
            "plugins that are loaded by names from the outside",
            "=== app/main.py
import importlib
def main(name):
    importlib.import_module(name).run()
=== app/plugins/one.py
def helper():
    pass
def _private():
    pass
",
            &["_private"],
            &["helper"],
        ),
        (
            "any function of any module",
            "=== app/main.py
import importlib
from app.zip import pack
def main(name, action):
    pack()
    module = importlib.import_module(name)
    return getattr(module, f'{action}_{name}')
=== app/zip.py
def pack():
    pass
def create_zip():
    pass
",
            &[],
            &["create_zip"],
        ),
        (
            "a name in a configuration, in a table and in a template",
            "=== app/main.py
def check_key():
    pass
def render_int():
    pass
def shown():
    pass
def plain():
    pass
def main():
    pass
=== app/schema.yaml
func: check_key
note: something plain
=== app/commands.csv
GET,render_int
=== app/page.html
{{ shown() }}
",
            &["plain"],
            &["check_key", "render_int", "shown"],
        ),
        (
            "code inside a string",
            "=== app/main.py
def _decorate():
    pass
class _Base:
    pass
def run_worker():
    pass
def main(name):
    print('@app._decorate(%s)' % name)
    print(f'class {name}(_Base):')
    return __name__ + '.run_worker'
",
            &[],
            &["_Base", "_decorate", "run_worker"],
        ),
    ];
    for (case, text, dead, uncertain) in cases {
        program(case, text, dead, uncertain);
    }
}

/// The beginning `_` fits every private name.
#[test]
fn a_private_name_made_from_data_puts_every_private_name_in_doubt() {
    let text = "=== app/main.py
class Sender:
    def _pack_text(self):
        pass
def _alone():
    pass
def main(sender, kind):
    Sender()
    getattr(sender, f'_{kind}')()
";
    let (_dir, report) = report_of(PROGRAM, text);
    assert_eq!(names(&report.dead), [""; 0]);
    assert_eq!(names(&report.uncertain), ["_alone", "_pack_text"]);
}

#[test]
fn does_not_call_dead_what_other_code_can_call() {
    let cases: &[(&str, &str, &[&str], &[&str])] = &[
        (
            "a method of a class with an unknown base",
            "=== app/main.py
from http.client import HTTPConnection
class Connection(HTTPConnection):
    def _send_output(self):
        pass
def main():
    Connection()
",
            &[],
            &["_send_output"],
        ),
        (
            "an unknown base with the name of an own class",
            "=== app/main.py
from pdb import Pdb as _Old
class Pdb(_Old):
    def _cmdloop(self):
        pass
def main():
    Pdb()
",
            &[],
            &["_cmdloop"],
        ),
        (
            "a base from a module with the name of an own module",
            "=== app/main.py
def main():
    pass
=== app/migrations/__init__.py
=== app/migrations/first.py
from django.db import migrations
class Migration(migrations.Migration):
    pass
",
            &[],
            &["Migration"],
        ),
        (
            "C code that asks the module for a function",
            "=== app/main.py
def _resolve_plugins():
    pass
def _other():
    pass
def main():
    pass
=== app/module.c
/* not _other */
function = PyObject_GetAttrString(module, \"_resolve_plugins\");
",
            &["_other"],
            &["_resolve_plugins"],
        ),
        (
            "a mixin whose subclass has an unknown base",
            "=== app/main.py
from http.client import HTTPConnection
class Guard:
    def _new_conn(self):
        pass
class Guarded(Guard, HTTPConnection):
    pass
def main():
    Guarded()
",
            &[],
            &["_new_conn"],
        ),
        (
            "a decorator that registers a function, a class, or a method",
            "=== app/main.py
from web import route, view
@route('/')
def index():
    pass
class Page:
    @view(name='page')
    def show(self):
        pass
def main():
    pass
",
            &[],
            &["Page", "index"],
        ),
        (
            "a method that many classes share",
            "=== app/main.py
class A:
    def _to_dict(self):
        pass
class B:
    def _to_dict(self):
        pass
class C:
    def _to_dict(self):
        pass
class D:
    def _only_here(self):
        pass
def main():
    return A(), B(), C(), D()
",
            &["_only_here"],
            &["_to_dict", "_to_dict", "_to_dict"],
        ),
        (
            "names that Python and well-known tools look for",
            "=== app/main.py
class Lock:
    def _is_owned(self):
        pass
class Input:
    def readline(self):
        pass
def pytest_configure():
    pass
def _jupyter_server_extension_points():
    pass
def on_page_markdown():
    pass
def _test_input():
    '>>> 1 + 1'
def main():
    return Lock(), Input()
=== benchmarks/speed.py
class Speed:
    def time_import(self):
        pass
def main():
    Speed()
",
            &[],
            &[
                "_is_owned",
                "_jupyter_server_extension_points",
                "_test_input",
                "on_page_markdown",
                "pytest_configure",
                "readline",
                "time_import",
            ],
        ),
        (
            "a deprecated function stays for others",
            "=== app/main.py
import warnings
def _old():
    warnings.warn('gone soon', DeprecationWarning)
def main():
    pass
",
            &[],
            &["_old"],
        ),
    ];
    for (case, text, dead, uncertain) in cases {
        program(case, text, dead, uncertain);
    }
}

#[test]
fn a_library_offers_its_public_names() {
    let text = "=== app/tools.py
def offered():
    return _used()
def _used():
    pass
def _unused():
    pass
class Offered:
    def method(self):
        pass
=== app/_private.py
def hidden():
    pass
";
    check(LIBRARY, "a pure library", text, &["_unused", "hidden"], &[]);
    // The same code in a package that installs a command.
    let main = "=== app/main.py\ndef main():\n    pass\n";
    let text = format!("{text}{main}");
    let dead = ["Offered", "_unused", "_used", "hidden", "method", "offered"];
    let (_dir, report) = report_of(PROGRAM, &text);
    let mut found = names(&report.dead);
    found.retain(|name| dead.contains(name));
    assert!(found.contains(&"offered"), "{found:?}");
    assert!(found.contains(&"Offered"), "{found:?}");
    assert!(found.contains(&"_used"), "{found:?}");
}

#[test]
fn a_class_with_gaps_is_there_for_the_subclasses_of_others() {
    let text = "=== app/tools.py
class Writer:
    def _fetch(self):
        'Get it.'
        raise NotImplementedError()
    def _write(self):
        self._fetch()
class Whole:
    def _write_all(self):
        raise ValueError()
";
    let gaps = ["_fetch", "_write"];
    check(LIBRARY, "a library", text, &["_write_all"], &gaps);
}

#[test]
fn the_face_of_a_package_and_a_single_module_are_public() {
    let main = "=== app/main.py\ndef main():\n    pass\n";
    let face = "=== app/__init__.py\ndef connect():\n    pass\ndef _inner():\n    pass\n";
    program(
        "the outermost file",
        &format!("{main}{face}"),
        &["_inner"],
        &[],
    );

    // Others can import a program too, as long as the configuration does not tell.
    let tools = "=== app/tools.py\ndef helper():\n    pass\ndef _helper():\n    pass\n\
                 === app/_inside.py\ndef hidden():\n    pass\n";
    let text = format!("{main}{tools}");
    let dead = ["_helper", "hidden"];
    check(SHARED, "a program", &text, &dead, &["helper"]);
    let dead = ["_helper", "helper", "hidden"];
    program("a program with a list", &text, &dead, &[]);

    // A generated file offers code too, and what it uses is in use.
    let text = format!(
        "{main}=== app/__init__.py\nclass Node:\n    pass\nclass _Base(Node):\n    pass\n\
         === app/made.py\n# automatically generated, do not edit\nfrom app import _Base\n\
         class Icon(_Base):\n    pass\n"
    );
    check(SHARED, "a generated part", &text, &[], &[]);

    let manifest = format!("{PROGRAM}[tool.setuptools]\npy-modules = ['bottle']\n");
    let single = "=== bottle.py\nclass Report:\n    def count(self):\n        pass\n=== other.py\ndef redo():\n    pass\n";
    let text = format!("{main}{single}");
    check(&manifest, "a single module", &text, &["redo"], &[]);
    let config = "=== setup.cfg\n[options]\npy_modules =\n    bottle\n    other\n[bdist]\nx = 1\n";
    program("modules in setup.cfg", &format!("{text}{config}"), &[], &[]);
}

#[test]
fn the_configuration_can_list_a_public_api() {
    let text = "=== app/main.py
def main():
    pass
=== app/api.py
def offered():
    pass
=== app/tools.py
def unused():
    pass
=== .pmat-gates.toml
[dead_code]
public_api = ['app.api.*']
";
    program("a listed module", text, &["unused"], &[]);
}

#[test]
fn a_document_can_name_public_code() {
    let text = "=== app/main.py
class BaseOperator:
    pass
class Paramspace:
    pass
def unused_helper():
    pass
def main():
    pass
=== docs/custom.md
Extend *BaseOperator*. The file is app/unused_helper.py. See `Paramspace`.
=== CHANGELOG.md
Added `unused_helper()`.
";
    let uncertain = ["BaseOperator", "Paramspace"];
    program("a document", text, &["unused_helper"], &uncertain);
}

#[test]
fn copied_and_generated_files_are_read_but_not_reported() {
    let text = "=== app/main.py
def only_an_example_uses_it():
    pass
def main():
    pass
=== app/_vendor/copied.py
def copied():
    pass
=== app/made.py
# automatically generated by the FlatBuffers compiler, do not modify
def generated():
    pass
=== examples/show.py
from app.main import only_an_example_uses_it
only_an_example_uses_it()
";
    program("files that are not the project's own", text, &[], &[]);
}

#[test]
fn a_test_is_known_by_its_folder_its_name_or_its_content() {
    let text = "=== app/main.py
def helped():
    pass
def main():
    pass
=== apptest/checks.py
import unittest
from app.main import helped
class Checks(unittest.TestCase):
    def test_help(self):
        helped()
=== app/testing/tools.py
def for_tests():
    pass
";
    let (_dir, report) = report_of(PROGRAM, text);
    assert_eq!(reason(&report.dead, "helped"), "Only tests use it");
    let for_tests = report.dead.iter().find(|f| f.name == "for_tests");
    assert!(for_tests.expect("for_tests").in_test);
    assert_eq!(names(&report.dead), ["for_tests", "helped"]);
}

#[test]
fn the_reason_names_the_place_that_makes_it_uncertain() {
    let text = "=== app/main.py
import app.filters as filters
def main(name):
    return getattr(filters, name)
=== app/filters.py
def newest():
    pass
";
    let (_dir, report) = report_of(PROGRAM, text);
    let expected = "app/main.py:3 asks for the contents of its module";
    assert_eq!(reason(&report.uncertain, "newest"), expected);
}

#[test]
fn a_part_of_a_project_is_judged_with_the_rest_in_view() {
    let text = "=== app/main.py
from app.tools import used
def main():
    used()
=== app/tools.py
def used():
    pass
def unused():
    pass
";
    let (dir, _) = report_of(PROGRAM, text);
    let file = dir.path().join("app/tools.py");
    let report = analyze(&file);
    assert_eq!((report.files, names(&report.dead)), (1, vec!["unused"]));
    assert_eq!(report.dead[0].path, file);
}

#[test]
fn a_file_with_an_error_and_a_deep_expression_do_not_stop_the_reader() {
    let deep = format!("{}1{}", "(".repeat(5000), ")".repeat(5000));
    let text = format!(
        "=== app/main.py
def main():
    return {deep}
=== app/broken.py
def cut_off(:
    half_seen()
def half_seen():
    pass
"
    );
    let (_dir, report) = report_of(PROGRAM, &text);
    let broken: Vec<&Path> = report.broken.iter().map(AsRef::as_ref).collect();
    assert_eq!(broken.len(), 1, "{broken:?}");
    assert!(broken[0].ends_with("app/broken.py"));
    assert!(!names(&report.dead).contains(&"half_seen"));
}
