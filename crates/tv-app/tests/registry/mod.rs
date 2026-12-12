#![allow(dead_code)]

use std::collections::BTreeSet;
use std::fmt::Debug;

pub fn assert_covered<M: Debug + Ord + Clone>(
    registry: &str,
    members: impl IntoIterator<Item = M>,
    covered: impl IntoIterator<Item = M>,
) -> usize {
    let members: BTreeSet<M> = members.into_iter().collect();
    let covered: BTreeSet<M> = covered.into_iter().collect();
    let missing: Vec<&M> = members.difference(&covered).collect();
    let stale: Vec<&M> = covered.difference(&members).collect();
    assert!(
        missing.is_empty(),
        "{registry}: {} of {} members have no check: {missing:?}",
        missing.len(),
        members.len()
    );
    assert!(
        stale.is_empty(),
        "{registry}: checks for members that no longer exist: {stale:?}"
    );
    members.len()
}

pub fn assert_present<M: Debug + Ord + Clone>(
    registry: &str,
    members: impl IntoIterator<Item = M>,
    have: impl IntoIterator<Item = M>,
) -> usize {
    let members: BTreeSet<M> = members.into_iter().collect();
    let have: BTreeSet<M> = have.into_iter().collect();
    let missing: Vec<&M> = members.difference(&have).collect();
    assert!(
        missing.is_empty(),
        "{registry}: {} of {} members have no check: {missing:?}",
        missing.len(),
        members.len()
    );
    members.len()
}

pub fn assert_covered_by_tests<M: Debug + Ord + Clone>(
    registry: &str,
    members: impl IntoIterator<Item = M>,
    table: &[(M, &str)],
    test_source: &str,
) -> usize {
    for (m, test) in table {
        assert!(
            test_source.contains(&format!("fn {test}(")),
            "{registry}: {m:?} names the test {test}, which does not exist"
        );
    }
    assert_covered(registry, members, table.iter().map(|(m, _)| m.clone()))
}
