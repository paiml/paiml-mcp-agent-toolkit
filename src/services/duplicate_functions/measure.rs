//! The numbers of the comparison. Each formula is proven in
//! `contracts/lean/Theorems/Quality/DuplicateFunctions.lean`.

#[provable_contracts_macros::contract(
    "duplicate-functions-v1.yaml",
    equation = "spare_lines_keep_the_longest"
)]
pub(super) fn spare_lines(lines: &[usize]) -> usize {
    lines.iter().sum::<usize>() - lines.iter().max().unwrap_or(&0)
}

/// The shared runs by the average number of runs. aprender gives the shared ones
/// by all of them, `j`; the average counts the shared ones twice: `2 j / (1 + j)`.
#[provable_contracts_macros::contract(
    "duplicate-functions-v1.yaml",
    equation = "similarity_share_of_average"
)]
pub(super) fn similarity(a: &[Run], b: &[Run]) -> f64 {
    let share = aprender::text::similarity::jaccard_similarity(a, b).unwrap_or(0.0);
    2.0 * share / (1.0 + share)
}

/// Whether two sets of these sizes can be similar enough: at most, every run of
/// the smaller one is in the larger one.
#[provable_contracts_macros::contract(
    "duplicate-functions-v1.yaml",
    equation = "size_filter_loses_nothing"
)]
pub(super) fn can_reach(a: usize, b: usize, threshold: f64) -> bool {
    2.0 * a.min(b) as f64 >= threshold * (a + b) as f64
}

/// A run of five symbols, in the form that aprender compares.
pub(super) struct Run([u8; 16]);

impl Run {
    pub(super) fn all(shingles: &[u64]) -> Vec<Self> {
        let digit = |nibble: u64| b"0123456789abcdef"[(nibble & 15) as usize];
        let run = |x: &u64| Self(std::array::from_fn(|i| digit(x >> (4 * i))));
        shingles.iter().map(run).collect()
    }
}

impl AsRef<str> for Run {
    fn as_ref(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or_default()
    }
}

/// The smallest of the runs under 96 orders: two functions agree in one place
/// with the probability of their similarity. No chance is involved, so every
/// run of pmat gives the same groups.
pub(super) fn signature(shingles: &[u64]) -> Vec<u64> {
    let mixed = |x: u64, order: u64| {
        let x = (x ^ order.wrapping_mul(0x9e37_79b9_7f4a_7c15)).wrapping_mul(0xff51_afd7_ed55_8ccd);
        x.rotate_left(31).wrapping_mul(0xc4ce_b9fe_1a85_ec53)
    };
    (0..96)
        .map(|order| shingles.iter().map(|&x| mixed(x, order)).min().unwrap_or(0))
        .collect()
}

#[cfg(test)]
#[path = "measure_tests.rs"]
mod tests;
