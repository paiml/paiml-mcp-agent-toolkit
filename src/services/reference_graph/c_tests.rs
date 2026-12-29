//! Planted dead code, and code that only looks dead, in C and C++.

use super::c_project::analyze;
use super::project::{Finding, Report};

/// Write the files of a project.
pub(super) fn write(files: &[(&str, &str)]) -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("a folder");
    for (name, text) in files {
        let path = folder.path().join(name);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
        std::fs::write(path, text).expect("a file");
    }
    folder
}

fn report(files: &[(&str, &str)]) -> Report {
    analyze(write(files).path())
}

pub(crate) fn names(findings: &[Finding]) -> Vec<&str> {
    let mut names: Vec<&str> = findings.iter().map(|f| f.name.as_str()).collect();
    names.sort_unstable();
    names
}

/// The names that a report holds as dead and as uncertain, in any order.
pub(super) fn check_names(report: &Report, case: &str, dead: &[&str], uncertain: &[&str]) {
    for (found, expected, state) in [
        (&report.dead, dead, "dead"),
        (&report.uncertain, uncertain, "uncertain"),
    ] {
        let mut expected = expected.to_vec();
        expected.sort_unstable();
        assert_eq!(names(found), expected, "{state} in the case: {case}");
    }
}

/// The dead and the uncertain names.
fn check(files: &[(&str, &str)], dead: &[&str], uncertain: &[&str]) {
    let report = report(files);
    assert_eq!(names(&report.dead), dead, "{:#?}", report.dead);
    assert_eq!(
        names(&report.uncertain),
        uncertain,
        "{:#?}",
        report.uncertain
    );
}

#[test]
fn a_program_uses_what_main_reaches() {
    let main = "#include \"a.h\"\n\
        static int used(void) { return helper(1); }\n\
        static int dead_one(void) { return dead_two(); }\n\
        int main(void) { return used(); }\n";
    let a = "#include \"a.h\"\n\
        int helper(int x) { return x; }\n\
        /* dead_two() is only named here */\n\
        int dead_two(void) { return 2; }\n";
    let header = "int helper(int x);\nint dead_two(void);\n";
    check(
        &[("main.c", main), ("a.c", a), ("a.h", header)],
        &["dead_one", "dead_two"],
        &[],
    );
}

#[test]
fn pointers_tables_and_macros_use_a_function() {
    let main = "#define RUN(name) cmd_##name()\n\
        #define LOG(x) log_it(x)\n\
        static void log_it(int x) { (void)x; }\n\
        static void cmd_list(void) {}\n\
        static void by_table(void) {}\n\
        static void by_field(void) {}\n\
        static void by_argument(void) {}\n\
        static void planted(void) {}\n\
        struct ops { void (*open)(void); };\n\
        static struct ops ops = { .open = by_field };\n\
        static void (*table[])(void) = { by_table, 0 };\n\
        int main(void) { atexit(by_argument); RUN(list); LOG(1); table[0](); ops.open(); }\n";
    check(&[("main.c", main)], &["planted"], &["cmd_list"]);
}

#[test]
fn a_static_function_belongs_to_its_file() {
    let a = "static int same(void) { return 1; }\nint main(void) { return same(); }\n";
    let b = "static int same(void) { return 2; }\n";
    let report = report(&[("a.c", a), ("b.c", b)]);
    assert_eq!(names(&report.dead), ["same"]);
    assert!(report.dead[0].path.ends_with("b.c"));
}

#[test]
fn a_file_can_include_another_one() {
    let a = "#include \"b.c\"\nint main(void) { return inner(); }\n";
    let b = "static int inner(void) { return 2; }\n";
    check(&[("a.c", a), ("b.c", b)], &[], &[]);
}

#[test]
fn a_library_offers_what_its_headers_declare() {
    let a = "#include \"a.h\"\n\
        int offered(void) { return 1; }\n\
        int not_declared(void) { return 1; }\n\
        static int planted(void) { return 1; }\n";
    let files = [
        ("CMakeLists.txt", "add_library(a SHARED src/a.c)\n"),
        ("src/a.c", a),
        ("include/a.h", "int offered(void);\n"),
    ];
    check(&files, &["planted"], &["not_declared"]);
    let main = ("src/main.c", "int main(void) { return 0; }\n");
    let both = [files[0], files[1], files[2], main];
    check(&both, &["planted"], &["not_declared", "offered"]);
    let internal = (
        "CMakeLists.txt",
        "add_library(a a.c)\nadd_executable(b main.c)\n",
    );
    let program = [internal, files[1], files[2], main];
    check(&program, &["not_declared", "offered", "planted"], &[]);
}

#[test]
fn something_outside_can_call_it() {
    let main = "int main(void) { return 0; }\n\
        __attribute__((constructor)) static void at_start(void) {}\n\
        static void DESTRUCTOR\nat_end(void)\n{\n}\n\
        #define other_name real_name\nstatic int other_name(void) { return 1; }\n\
        EMSCRIPTEN_KEEPALIVE\n\
        int from_the_page(void) { return 1; }\n\
        int _sbrk(void) { return 1; }\n\
        #if 0\n\
        static int switched_off(void) { return 1; }\n\
        #endif\n";
    check(
        &[("main.c", main)],
        &[],
        &["_sbrk", "at_end", "at_start", "from_the_page"],
    );
}

#[test]
fn only_tests_use_it() {
    let a = "int tested(void) { return 1; }\nint main(void) { return 0; }\n";
    let test = "int tested(void);\nstatic void helper(void) { tested(); }\n\
        static void left_over(void) {}\n\
        int main(void) { helper(); }\n";
    let report = report(&[("a.c", a), ("tests/test_a.c", test)]);
    assert_eq!(names(&report.dead), ["left_over", "tested"]);
    let tested = report.dead.iter().find(|f| f.name == "tested");
    assert_eq!(tested.expect("it").reason, "Only tests use it");
}

#[test]
fn methods_of_a_class() {
    let header = "namespace app {\n\
        class Shape : public Base {\n public:\n  Shape();\n  int area() const;\n  int planted() const;\n\
          int inside() { return 1; }\n  int planted_inside() { return 1; }\n};\n\
        class Base { public: virtual int area() const = 0; };\n\
        class View : public QWidget { void paintEvent(); };\n}\n";
    let source = "#include \"shape.hpp\"\nnamespace app {\n\
        Shape::Shape() { helper(); }\n\
        int Shape::area() const { return inside(); }\n\
        int Shape::planted() const { return 2; }\n\
        void View::paintEvent() {}\n\
        namespace { int helper() { return 1; } int planted_helper() { return 1; } }\n\
        template <typename T> T twice(T x) { return x + x; }\n\
        template <typename T> T planted_template(T x) { return x; }\n}\n\
        TEST(Shape, Area) { EXPECT_EQ(1, 1); }\n\
        int main() { app::Shape s; const app::Base& b = s; return app::twice<int>(b.area()); }\n";
    check(
        &[("shape.hpp", header), ("main.cpp", source)],
        &[
            "planted",
            "planted_helper",
            "planted_inside",
            "planted_template",
        ],
        &["paintEvent"],
    );
}

#[test]
fn a_macro_goes_on_after_a_comment() {
    let main = "static void scale_int(void) {}\n\
        static void get_a_name(void) {}\n\
        static void planted(void) {}\n\
        #define GET(of, what) of ## _a_ ## what()\n\
        #define SCALE(TYPE) \\\n{ \\\n  int a = 1 / 2; \\\n  /* up to -3 */ \\\n  scale_##TYPE(); \\\n}\n\
        int main(void) { SCALE(int); GET(get, name); return 0; }\n";
    check(
        &[("main.c", main)],
        &["planted"],
        &["get_a_name", "scale_int"],
    );
}

#[test]
fn a_file_that_the_build_makes_can_call_it() {
    let main = "#include \"config.h\"\n\
        static void maybe_called(void) {}\n\
        #include \"generated.inc\"\n\
        static void planted(void) {}\n\
        int main(void) { return 0; }\n";
    // `config.h` stands above every function, so it cannot call a static one.
    let known = ("generated.inc", "maybe_called();\n");
    check(&[("main.c", main), known], &["planted"], &[]);
    check(&[("main.c", main)], &["planted"], &["maybe_called"]);
}

#[test]
fn the_input_of_a_generator_names_a_function() {
    let main = "void cmd_open(void) {}\nvoid planted(void) {}\nint main(void) { return 0; }\n";
    let input = ("commands.spec", "'open' -> call cmd_open()\n");
    check(&[("main.c", main), input], &["planted"], &["cmd_open"]);
}

#[test]
fn a_macro_in_a_header_offers_it() {
    let header = "PLUGIN_API int offered(int x);\nint planted(int x);\n";
    let main = "#include \"a.h\"\nint offered(int x) { return x; }\n\
        int planted(int x) { return x; }\nint main(void) { return 0; }\n";
    check(
        &[("a.h", header), ("main.c", main)],
        &["planted"],
        &["offered"],
    );
}

#[test]
fn the_macros_of_glib_call_the_functions_of_a_type() {
    let main = "G_DEFINE_TYPE(MyPage, my_page, G_TYPE_OBJECT)\n\
        static void my_page_init(MyPage* page) {}\n\
        static void my_page_class_init(MyPageClass* class) {}\n\
        static void my_page_planted(MyPage* page) {}\n\
        int main(void) { return 0; }\n";
    check(&[("main.c", main)], &["my_page_planted"], &[]);
}

#[test]
fn a_macro_before_the_name_of_a_class() {
    let header = "class LIB_EXPORT Token {\n public:\n  int used();\n  int planted();\n};\n";
    let main = "#include \"token.hpp\"\nint Token::used() { return 1; }\n\
        int Token::planted() { return 1; }\nint main() { Token t; return t.used(); }\n";
    check(
        &[("token.hpp", header), ("main.cpp", main)],
        &["planted"],
        &[],
    );
}

#[test]
fn the_data_of_a_test_is_not_code() {
    let files = [
        ("main.c", "int main(void) { return 0; }\n"),
        (
            "test/cfg/std.c",
            "void bad_use(void) { free(1); }\nstatic void one(void) {}\n",
        ),
    ];
    check(&files, &["one"], &[]);
}

#[test]
fn a_call_between_the_parameters_and_the_body() {
    let main = "static constexpr bool is_quick() { return true; }\n\
        static constexpr bool planted() { return true; }\n\
        void run(int value) noexcept(is_quick()) { }\n\
        int main() { run(1); }\n";
    check(&[("main.cpp", main)], &["planted"], &[]);
}
