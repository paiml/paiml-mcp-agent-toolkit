//! Each case is a small private project with a program in `src/main.js`.
//!
//! A case names what has to be dead and what has to be uncertain. All other definitions have to
//! count as used.

use super::project::{Finding, Report};
use super::script_project::analyze;
use std::path::Path;
use tempfile::TempDir;

const PRIVATE: &str = r#"{"name": "app", "version": "1.0.0", "private": true}"#;
const LIBRARY: &str = r#"{"name": "lib", "version": "1.0.0", "main": "src/main.js"}"#;
const SHARED: &str =
    r#"{"name": "tool", "version": "1.0.0", "main": "src/main.js", "bin": "src/main.js"}"#;

/// Write `text`, which holds files behind lines such as `=== src/main.js`, and analyze it.
fn report_of(manifest: &str, text: &str) -> (TempDir, Report) {
    let dir = TempDir::new().expect("a directory");
    let write = |name: &str, text: &str| {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
        std::fs::write(path, text).expect("a file");
    };
    write("package.json", manifest);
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
    let planted = "=== src/planted.js\nfunction planted() {}\nexport const VALUE = 1;\n";
    let (_dir, report) = report_of(manifest, &format!("{text}{planted}"));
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
        PRIVATE,
        "=== src/main.js
import { used, Shape } from './tools';
used();
new Shape().area();
function alone() {
  return chained();
}
function chained() {}
=== src/tools.ts
export function used() {}
export function forgotten() {}
export const arrow = (a: number) => a;
export class Shape {
  #secret() {}
  area(): number { return 1; }
  private hidden() {}
  size() {}
}
class Lost extends Shape {}
export function checked() {}
=== src/tools.test.ts
import { checked } from './tools';
test('it', () => checked());
",
    );
    let dead = [
        "#secret",
        "Lost",
        "alone",
        "arrow",
        "chained",
        "checked",
        "forgotten",
        "hidden",
        "size",
    ];
    assert_eq!(names(&report.dead), dead);
    assert_eq!(names(&report.uncertain), [""; 0]);
    assert_eq!(reason(&report.dead, "alone"), "No code uses it");
    assert_eq!(reason(&report.dead, "checked"), "Only tests use it");
    let chained = reason(&report.dead, "chained");
    assert_eq!(chained, "Only `alone` uses it, which is unused");
    let forgotten = report.dead.iter().find(|f| f.name == "forgotten");
    let forgotten = forgotten.expect("a finding");
    assert_eq!(forgotten.path, dir.path().join("src/tools.ts"));
    assert_eq!((forgotten.line, forgotten.lines), (2, 1));
}

#[test]
fn does_not_call_dead_what_other_code_can_call() {
    let cases: &[(&str, &str, &[&str], &[&str])] = &[
        (
            "every way to import",
            "=== src/main.js
import first, { a as b, c } from './one';
import * as all from './two';
import type { T } from './three';
export { d as e } from './one';
const { f, g: h } = require('./four');
const five = require('./five');
const { i } = await import('./six');
first(); b(); c(); all.j(); f(); h(); five.k(); i(T);
import('./seven').then(({ l }) => l());
require('./eight').m();
=== src/one.js
export default function one() {}
export function a() {}
export const c = function () {};
export function d() {}
=== src/two.js
function inner() {}
export { inner as j };
=== src/three.ts
export class T {}
=== src/four.js
function f() {}
const g = () => {};
module.exports = { f, g };
=== src/five.js
exports.k = function () {};
=== src/six/index.ts
export async function i() {}
=== src/seven.mjs
export function* l() {}
=== src/eight.cjs
module.exports.m = () => {};
",
            &[],
            &["d"],
        ),
        (
            "a default export under another name, and through another file",
            "=== src/main.jsx
import { Button, Panel } from './parts';
import Whole from './whole';
render(<Button><Panel.Title /></Button>, Whole);
=== src/parts/index.js
export { default as Button } from './button';
export * from './panel';
=== src/parts/button.jsx
const Real = () => <b />;
export default Real;
=== src/parts/panel.jsx
export class Panel {}
Panel.Title = function () {};
=== src/whole.js
class Inside {}
module.exports = Inside;
",
            &[],
            &[],
        ),
        (
            "all exports of a module at once",
            "=== src/main.js
import views from './views';
show({ ...views });
=== src/views.js
import { Edit } from './edit';
const List = () => null;
export default { edit: Edit, list: List };
=== src/edit.js
export const Edit = () => null;
=== src/other.js
import * as handlers from './handlers';
import * as steps from './steps';
Object.values(steps).forEach((step) => step());
export const run = (name) => handlers[name]();
=== src/handlers.js
export function start() {}
=== src/steps.js
export function first() {}
",
            &[],
            &["run", "first", "start"],
        ),
        (
            "methods that something else calls",
            "=== src/main.js
import { Component } from 'react';
class View extends Component { componentDidMount() {} }
class Text { toString() { return ''; } get size() { return 1; } }
class Queue { constructor() {} handle = () => {}; run() { this.handle(); } lost() {} }
class Router { onOpen() {} other() {} go(name) { this[`on${name}`](); } }
class Table { left() {} go(name) { this[name](); } }
new View(); new Text().size; new Queue().run(); new Router().go(); new Table().go();
const { taken } = new (class Box { taken() {} })();
const make = () => class Table extends Component { sort = () => {}; pick() { this.sort(); } };
make();
",
            &["lost", "other"],
            &["componentDidMount", "toString", "onOpen", "left"],
        ),
        (
            "interfaces, abstract classes and decorators",
            "=== src/main.ts
import { Guard } from 'web';
interface Shape { area(): number }
class Door implements Guard { open() {} }
class Round implements Shape { area() { return 1; } }
abstract class Base { abstract draw(): void; help() {} }
class Real extends Base { draw() {} }
@Injectable() class Service { find() {} }
class Page { @Input() title() {} }
new Door(); new Round(); new Real(); new Page();
",
            &["draw", "help"],
            &["open", "area", "Service", "title"],
        ),
        (
            "tests whose exports a runner takes",
            "=== src/main.js
console.log(1);
=== src/button.stories.js
export const Primary = () => null;
function lost() {}
=== src/testHelpers/render.js
export function render() {}
export function forgotten() {}
=== src/a.test.js
import { render } from './testHelpers/render';
render();
",
            &["forgotten", "lost"],
            &[],
        ),
        (
            "a page beside a package with that name, a mock, the default of a module",
            "=== package.json
{\"private\": true, \"dependencies\": {\"next-text\": \"1\"}}
=== src/pages/index.js
import { words } from 'next-text/pages';
export default function Home() { return words(); }
=== src/pages/index.test.js
import Home from './index';
Home();
=== src/setup.js
require('./plugin').default(1);
=== src/plugin.js
function start() {}
function lost() {}
export default start;
=== src/__mocks__/net.js
export const fetchAll = () => [];
=== runner.config.js
export default { before: './tests/first.js' };
=== tests/first.js
import { helper } from './second';
export default function first() { helper(); }
=== tests/second.js
import './first';
export function helper() {}
=== tools/config/src/index.js
export { makeRules as rules } from './make.js';
=== tools/config/src/make.js
export function makeRules() {}
=== lint.config.js
import { rules } from '@own/config';
export default rules();
=== src/testdata/plugin.js
import { Query } from './query';
export { Query as Search };
=== src/testdata/query.js
export class Query {}
=== src/routes/admin.js
export const title = () => 1;
export default function Admin() {}
=== src/uses_title.js
import { title } from './routes/admin';
title();
=== src/api.js
export const load = () => net();
load();
=== tests/api-stub.js
export const load = () => 1;
export const nobody = () => 1;
=== tests/a.test.js
import './api-stub';
",
            &["lost", "nobody"],
            &["Admin", "Home"],
        ),
        (
            "a package with the name of a file",
            "=== src/main.js
import hash from 'hash';
import { deep } from 'app/tools/deep';
hash(deep());
=== lib/other/hash.js
export function mine() {}
=== src/tools/deep.js
export function deep() {}
export function lost() {}
",
            &["lost"],
            &["mine"],
        ),
        (
            "a name in a string, a page or a comment",
            "=== src/main.js
import './other';
import './named';
call('fromText');
=== src/other.js
export function fromText() {}
export function fromPage() {}
=== src/named.js
export function getServerSideProps() {}
=== src/view.vue
<a @click=\"fromPage\">x</a>
",
            &[],
            &["fromText", "fromPage", "getServerSideProps"],
        ),
        (
            "a file that no code imports",
            "=== src/main.js
console.log(1);
=== pages/about.jsx
export default function About() { return null; }
export function named() {}
function alone() {}
",
            &["alone"],
            &["About", "named"],
        ),
        (
            "scripts that share their names",
            "=== src/main.js
start();
=== src/shared.js
function start() {}
function lost() {}
",
            &["lost"],
            &[],
        ),
        (
            "scripts that a page loads",
            "=== index.html
<script src='src/shared.js'></script>
=== src/shared.js
function start() {}
",
            &[],
            &["start"],
        ),
        (
            "copied and generated code uses others, and is no finding itself",
            "=== vendor/lib.js
function copied() { ours(); }
=== src/api.generated.ts
// @generated
export function made() { ours(); }
=== src/ours.js
function ours() {}
",
            &[],
            &[],
        ),
    ];
    for (case, text, dead, uncertain) in cases {
        check(PRIVATE, case, text, dead, uncertain);
    }
}

#[test]
fn a_package_offers_what_it_exports() {
    let text = "=== src/main.js
export function offered() {}
export class Shape { area() {} #secret() {} }
function alone() {}
";
    check(LIBRARY, "a library", text, &["#secret", "alone"], &[]);
    let uncertain = ["Shape", "offered"];
    let text = format!("{text}=== src/entry.js\nimport './main';\n");
    check(
        SHARED,
        "a command that others can import",
        &text,
        &["#secret", "alone"],
        &uncertain,
    );
    let listed = format!("{text}=== .pmat-gates.toml\n[dead_code]\npublic_api = ['offered']\n");
    check(SHARED, "a listed API", &listed, &["Shape", "alone"], &[]);
}

#[test]
fn a_file_with_an_error_and_a_deep_expression_do_not_stop_the_reader() {
    let deep = format!("const x = {}1{};\n", "(".repeat(20_000), ")".repeat(20_000));
    let text = format!(
        "=== src/main.js\nfunction broken( {{\nfunction inBroken() {{}}\nmentioned\n\
         === src/deep.js\n{deep}\n=== src/named.js\nexport function mentioned() {{}}\n"
    );
    let (dir, report) = report_of(PRIVATE, &text);
    assert_eq!(report.broken, [dir.path().join("src/main.js")]);
    assert_eq!(names(&report.dead), [""; 0]);
}

#[test]
fn only_the_asked_part_is_reported_but_all_code_counts() {
    let text = "=== src/main.js
import { a } from './part/one';
a();
function outsideOfThePart() {}
=== src/part/one.js
export function a() {}
function b() {}
";
    let (dir, _) = report_of(PRIVATE, text);
    let report = analyze(&dir.path().join("src/part"));
    assert_eq!(names(&report.dead), ["b"]);
    assert_eq!(report.files, 1);
    let one = analyze(&dir.path().join("src/part/one.js"));
    assert_eq!(names(&one.dead), ["b"]);
    assert!(Path::new(&one.dead[0].path).ends_with("one.js"));
}
