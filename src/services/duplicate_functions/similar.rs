//! Which duplicates are similar to each other? A hint, never a verdict.

use super::measure::{can_reach, signature, similarity, Run};
use super::read::hash;
use super::{Function, Group, Kind};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap};

/// Joins classes of duplicates that are similar to the largest one of a group.
/// Comparing with that one only keeps a chain of small steps from ending up in
/// one group whose ends have nothing in common.
pub(super) fn similar(
    functions: &[Function],
    classes: &[Vec<usize>],
    threshold: f64,
) -> Vec<Group> {
    let of = |class: usize| &functions[classes[class][0]];
    let rows = if threshold >= 0.7 { 4 } else { 2 };
    let signatures: Vec<Vec<u64>> = (0..classes.len())
        .into_par_iter()
        .map(|c| signature(&of(c).shingles))
        .collect();
    let mut order: Vec<usize> = (0..classes.len()).collect();
    order.sort_by_key(|&c| (std::cmp::Reverse(of(c).shingles.len()), classes[c][0]));
    let mut heads: HashMap<(bool, usize, &[u64]), Vec<usize>> = HashMap::new();
    let mut joined: BTreeMap<usize, (f64, Vec<usize>)> = BTreeMap::new();
    for class in order {
        let bands = || signatures[class].chunks(rows).enumerate();
        let mut near: Vec<usize> = bands()
            .filter_map(|(band, part)| heads.get(&(of(class).test, band, part)))
            .flatten()
            .copied()
            .collect();
        near.sort_unstable();
        near.dedup();
        let runs = Run::all(&of(class).shingles);
        let best = near
            .into_iter()
            .filter(|&head| {
                can_reach(of(class).shingles.len(), of(head).shingles.len(), threshold)
                    && !of(class).is_inside(of(head))
            })
            .filter_map(|head| {
                let same = similarity(&runs, &Run::all(&of(head).shingles));
                (same >= threshold).then_some((same, head))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
        if let Some((similarity, head)) = best {
            let group = joined.entry(head).or_insert((1.0, Vec::new()));
            group.0 = group.0.min(similarity);
            group.1.push(class);
        } else {
            for (band, part) in bands() {
                heads
                    .entry((of(class).test, band, part))
                    .or_default()
                    .push(class);
            }
        }
    }
    let group = |(head, (similarity, others)): (usize, (f64, Vec<usize>))| {
        let mut members: Vec<usize> = others
            .iter()
            .chain([&head])
            .flat_map(|&c| classes[c].iter().copied())
            .collect();
        members.sort_unstable();
        let contents: std::collections::BTreeSet<String> = members
            .iter()
            .map(|&i| functions[i].renamed.to_string())
            .collect();
        Group {
            fingerprint: hash(contents.iter().map(String::as_str)),
            kind: Kind::Similar,
            similarity,
            members,
        }
    };
    joined.into_iter().map(group).collect()
}
