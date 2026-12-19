use super::*;
use tempfile::TempDir;

#[test]
fn test_cb1060_mutation_hole_and_clean() {
    let dir = TempDir::new().expect("tempdir");
    let f = dir.path().join("src/Lib.antt");
    fs::create_dir_all(f.parent().expect("parent")).expect("mkdir");
    fs::write(&f, "f : ℕ → ℕ\nf x = ?todo\n").expect("write");
    let bad = detect_cb1060_antt_holes(dir.path());
    assert_eq!(bad.len(), 1);
    assert_eq!(bad[0].severity, Severity::Error);
    // Clean restoration (comments & identifier ? must not trigger)
    fs::write(&f, "-- ?comment\nget_elem? : ℕ → ℕ\nget_elem? x = x\n").expect("write");
    assert!(detect_cb1060_antt_holes(dir.path()).is_empty());
}

#[test]
fn test_cb1061_axiom_allowlist_and_fail_closed() {
    let dir = TempDir::new().expect("tempdir");
    let f = dir.path().join("src/Lib.antt");
    fs::create_dir_all(f.parent().expect("parent")).expect("mkdir");
    fs::write(&f, "axiom my_ax : Type\n").expect("write");
    assert_eq!(detect_cb1061_antt_axioms(dir.path()).len(), 1);
    // Allowlist suppresses
    fs::write(
        dir.path().join("antt-project.json"),
        r#"{"name":"demo","axioms":["Lib.my_ax"]}"#,
    )
    .expect("write");
    assert!(detect_cb1061_antt_axioms(dir.path()).is_empty());
    // Malformed JSON fails closed
    fs::write(dir.path().join("antt-project.json"), "{broken").expect("write");
    let res = detect_cb1061_antt_axioms(dir.path());
    assert_eq!(res.len(), 2);
}

#[test]
fn test_cb1062_bazel_bypasses_and_aliases_and_comments() {
    let dir = TempDir::new().expect("tempdir");
    fs::write(
        dir.path().join("BUILD.bazel"),
        r#"
load("@rattle//bazel:rules.bzl", rlib = "rattle_library")
# rattle_library(name = "commented", proved = False)
rlib(
    name = "bad",
    proved = False,
    unproved = ["foo"],
    axioms = ["bar"],
    doc = """proved = False""",
)
rattle_library(name = "clean", proved = True, unproved = [])
"#,
    )
    .expect("write");
    let v = detect_cb1062_bazel_proof_bypasses(dir.path());
    assert_eq!(v.len(), 3);
    assert!(v.iter().all(|x| x.severity == Severity::Error));
}

#[test]
fn test_cb1063_cb1065_rattle_ffi_and_panics() {
    let dir = TempDir::new().expect("tempdir");
    let f = dir.path().join("src/lib.rt");
    fs::create_dir_all(f.parent().expect("parent")).expect("mkdir");
    let sample = format!(
        "extern \"C\" {{ fn raw_c(); }}\n\
         extern \"C\" fn verified_abi() requires {{ ⊤ }} {{ }}\n\
         asm fn raw_asm() {{}}\n\
         fn bad() requires {{ ⊤ }} {{ todo!(); {p}\"boom\"); }}\n\
         fn ok() panics_only_if {{ ⊤ }} {{ {p}\"allowed\"); }}\n",
        p = concat!("panic!", "("),
    );
    fs::write(&f, sample).expect("write");
    let ffi = detect_cb1063_rattle_ffi_axioms(dir.path());
    assert_eq!(ffi.len(), 2);
    let panics = detect_cb1065_rattle_panic_escapes(dir.path());
    assert_eq!(panics.len(), 2);
}

#[test]
fn test_cb1066_native_extensions() {
    let dir = TempDir::new().expect("tempdir");
    fs::write(
        dir.path().join("antt-project.json"),
        r#"{"name":"x","native-extensions":["ext.so"]}"#,
    )
    .expect("write");
    assert_eq!(detect_cb1066_antt_native_extensions(dir.path()).len(), 1);
    fs::write(
        dir.path().join("antt-project.json"),
        r#"{"name":"x","native-extensions":[]}"#,
    )
    .expect("write");
    assert!(detect_cb1066_antt_native_extensions(dir.path()).is_empty());
}
