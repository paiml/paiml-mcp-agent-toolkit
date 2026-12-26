//! rustc puts the unused methods, fields and variants of one type into one
//! message. The report counted the first of them, or none from seven on (#2803).

use super::{CargoDeadCodeAnalyzer, DeadCodeKind};

const MANIFEST: &str = "[package]\nname = \"groups\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";

/// Two unused fields, three methods, two variants, seven methods whose names
/// rustc leaves out, two items of mixed kinds, and one of each single form.
const SOURCE: &str = r"struct Counter { value: u8, step: u8, limit: u8 }
impl Counter {
    fn first(&self) {}
    fn second(&self) {}
    fn third(&self) {}
}
enum Color { Red, Green, Blue }
struct Many;
impl Many {
    fn m1(&self) {} fn m2(&self) {} fn m3(&self) {} fn m4(&self) {}
    fn m5(&self) {} fn m6(&self) {} fn m7(&self) {}
}
struct Mixed;
impl Mixed { const LIMIT: u8 = 1; fn build() -> Self { Mixed } }
struct Alone { ü: u8, only: u8 }
impl Alone { fn one(&self) {} }
fn free() {}
const C: u8 = 1;
static S: u8 = 1;
trait T {}
type A = u8;
struct Never;
enum Nope { X }
fn main() {
    let c = Counter { value: 1, step: 2, limit: 3 };
    if let Color::Red = Color::Red {}
    let _ = (Many, Mixed, c.value);
    let a = Alone { ü: 1, only: 2 };
    let _ = a.ü;
}
";

#[tokio::test]
async fn every_item_of_a_grouped_message_is_reported() {
    let package = tempfile::tempdir().expect("temporary folder");
    std::fs::create_dir(package.path().join("src")).expect("folder src");
    std::fs::write(package.path().join("Cargo.toml"), MANIFEST).expect("manifest");
    std::fs::write(package.path().join("src/main.rs"), SOURCE).expect("source");

    let report = CargoDeadCodeAnalyzer::new(package.path())
        .without_cache()
        .analyze()
        .await
        .expect("the package compiles");

    use DeadCodeKind::{
        Constant, Enum, Field, Function, Method, Static, Struct, Trait, TypeAlias, Variant,
    };
    let mut expected = vec![
        (1, "limit", Field),
        (1, "step", Field),
        (3, "first", Method),
        (4, "second", Method),
        (5, "third", Method),
        (7, "Blue", Variant),
        (7, "Green", Variant),
    ];
    expected.extend(["m1", "m2", "m3", "m4"].map(|name| (10, name, Method)));
    expected.extend(["m5", "m6", "m7"].map(|name| (11, name, Method)));
    expected.extend([
        (14, "LIMIT", Constant),
        (14, "build", Method),
        (15, "only", Field),
        (16, "one", Method),
        (17, "free", Function),
        (18, "C", Constant),
        (19, "S", Static),
        (20, "T", Trait),
        (21, "A", TypeAlias),
        (22, "Never", Struct),
        (23, "Nope", Enum),
    ]);
    let mut found: Vec<_> = report
        .files_with_dead_code
        .iter()
        .flat_map(|file| &file.dead_items)
        .map(|item| (item.line, item.name.as_str(), item.kind.clone()))
        .collect();
    found.sort_by_key(|(line, name, _)| (*line, name.to_string()));
    assert_eq!(found, expected);
    assert_eq!(report.total_dead_items, expected.len());
}
