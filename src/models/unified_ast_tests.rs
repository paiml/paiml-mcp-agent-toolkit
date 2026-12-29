use super::*;

// === BytePos tests ===

#[test]
fn test_byte_pos_ordering() {
    let pos1 = BytePos(10);
    let pos2 = BytePos(20);
    assert!(pos1 < pos2);
    assert!(pos2 > pos1);
    assert!(pos1 <= pos1);
}

#[test]
fn test_byte_pos_equality() {
    let pos1 = BytePos(50);
    let pos2 = BytePos(50);
    assert_eq!(pos1, pos2);
}

// === Span tests ===

#[test]
fn test_span_new() {
    let span = Span::new(10, 50);
    assert_eq!(span.start.0, 10);
    assert_eq!(span.end.0, 50);
}

#[test]
fn test_span_is_empty() {
    let empty_span = Span::new(10, 10);
    assert!(empty_span.is_empty());

    let non_empty = Span::new(0, 1);
    assert!(!non_empty.is_empty());
}

#[test]
fn test_span_is_empty_invalid() {
    let invalid_span = Span::new(50, 30);
    assert!(invalid_span.is_empty());
}

#[test]
fn test_span_equality() {
    let span1 = Span::new(0, 100);
    let span2 = Span::new(0, 100);
    assert_eq!(span1, span2);
}

// === Location tests ===

fn check_location_new(start: u32, end: u32) {
    let loc = Location::new(PathBuf::from("test.rs"), start, end);
    assert_eq!(loc.file_path, PathBuf::from("test.rs"));
    assert_eq!(loc.span.start.0, start);
    assert_eq!(loc.span.end.0, end);
}

#[test]
fn test_location_new() {
    check_location_new(0, 100);
}

#[test]
fn test_location_new_other_values() {
    check_location_new(100, 200);
}

#[test]
fn test_location_equality() {
    let loc1 = Location::new(PathBuf::from("test.rs"), 0, 100);
    let loc2 = Location::new(PathBuf::from("test.rs"), 0, 100);
    assert_eq!(loc1, loc2);
}
