use super::*;

/// The formula of the contract, for every pair of subsets of five runs.
#[test]
fn the_similarity_is_the_proven_fraction_for_all_small_sets() {
    let set = |bits: u64| (0..5).filter(|i| bits >> i & 1 == 1).collect::<Vec<u64>>();
    for (a, b) in (1..32).flat_map(|a| (1..32).map(move |b| (a, b))) {
        let (left, right, shared) = (set(a), set(b), set(a & b).len());
        let share = 2.0 * shared as f64 / (left.len() + right.len()) as f64;
        let found = similarity(&Run::all(&left), &Run::all(&right));
        assert!((found - share).abs() < 1e-12, "{left:?} {right:?}: {found}");
        assert_eq!(found, similarity(&Run::all(&right), &Run::all(&left)));
        assert_eq!((found - 1.0).abs() < 1e-12, a == b);
        for threshold in [0.5, 0.8, share] {
            let possible = can_reach(left.len(), right.len(), threshold);
            assert!(
                share < threshold || possible,
                "{left:?} {right:?} at {threshold}"
            );
        }
    }
}

#[test]
fn all_lines_but_those_of_the_longest_function_are_spare() {
    for (lines, spare) in [(&[][..], 0), (&[7], 0), (&[12, 12], 12), (&[5, 9, 6], 11)] {
        assert_eq!(spare_lines(lines), spare, "{lines:?}");
    }
}

#[test]
fn different_runs_have_different_texts() {
    let runs = Run::all(&[0, 1, 16, 1 << 60, u64::MAX]);
    let texts: std::collections::BTreeSet<&str> = runs.iter().map(AsRef::as_ref).collect();
    assert_eq!(texts.len(), 5);
    assert!(texts.iter().all(|text| text.len() == 16));
}

#[test]
fn equal_sets_have_equal_signatures_in_any_order() {
    assert_eq!(signature(&[3, 1, 2]), signature(&[1, 2, 3]));
    assert_ne!(signature(&[1, 2, 3]), signature(&[1, 2, 4]));
}
