//! Which versions are in another one, as far as anybody can tell: of each
//! device runs of its versions, "from its 5th to its 9th".
//!
//! A vector ([`crate::vv`]) counts from the first one. That is right for what
//! a version takes the place of, but not for what is *in* it: of what 1.1.1
//! made, or after a session nobody watched, nobody can tell what these saves
//! went on from ([`super::lineage`]). A run starts anew there. It leaves open
//! what came before and says all that came after, so that one unclear
//! version doesn't make every later one unclear.

use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

/// `{device id: [[5, 9], [12, 12]]}`: runs of its versions, each from one
/// count to another, both included; in order, none touching the next.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Known(BTreeMap<String, Vec<(u64, u64)>>);

/// How many runs of a device a version keeps, the latest ones. A device gets
/// another one with each unclear version of it that somebody went on from or
/// passed over. Without the older ones a device that comes back with such an
/// old version is asked once more.
const KEPT: usize = 8;

impl<'de> Deserialize<'de> for Known {
    /// What isn't understood here, written by a later Ludonimbus, counts as
    /// not said. The version itself stays readable.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Known, D::Error> {
        let said = serde_json::Value::deserialize(d)?;
        let mut known = Known::default();
        for (device, runs) in said.as_object().into_iter().flatten() {
            let runs: Vec<(u64, u64)> = Vec::deserialize(runs).unwrap_or_default();
            runs.into_iter().for_each(|(from, to)| known.add(device, from, to));
        }
        Ok(known)
    }
}

impl Known {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn runs(&self, device: &str) -> &[(u64, u64)] {
        self.0.get(device).map_or(&[], Vec::as_slice)
    }

    /// Whether the `n`th version of `device` is in.
    pub fn has(&self, device: &str, n: u64) -> bool {
        self.runs(device).iter().any(|(from, to)| (from..=to).contains(&&n))
    }

    /// The devices that some versions in it are of.
    pub fn devices(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    /// Those of the versions `from` to `to` of `device` that are in.
    pub fn between(&self, device: &str, from: u64, to: u64) -> impl Iterator<Item = u64> + '_ {
        self.runs(device).iter().flat_map(move |r| r.0.max(from)..=r.1.min(to))
    }

    /// Whether something of `device` up to its `n`th is in and not in
    /// `other`. What both leave open says nothing.
    pub fn has_more_than(&self, other: &Known, device: &str, n: u64) -> bool {
        let in_other = |from, to| other.runs(device).iter().any(|r| r.0 <= from && to <= r.1);
        self.runs(device).iter().any(|&(from, to)| from <= n && !in_other(from, to.min(n)))
    }

    /// The versions of `device` with the counts `from` to `to` are in, too.
    /// They become one run with those they touch. A gap stays: a version in
    /// there would be taken for one that is in.
    pub fn add(&mut self, device: &str, mut from: u64, mut to: u64) {
        // One without a count of its own can't be told from others by it.
        if from == 0 || from > to {
            return;
        }
        let runs = self.0.entry(device.to_string()).or_default();
        runs.retain(|r| {
            let apart = r.1 + 1 < from || to + 1 < r.0;
            if !apart {
                (from, to) = (from.min(r.0), to.max(r.1));
            }
            apart
        });
        runs.insert(runs.partition_point(|r| r.0 < from), (from, to));
    }

    /// What `other` has is in, too.
    pub fn join(&mut self, other: &Known) {
        for (device, runs) in &other.0 {
            runs.iter().for_each(|&(from, to)| self.add(device, from, to));
        }
    }

    /// What `other` has isn't in any more.
    pub fn without(mut self, other: &Known) -> Known {
        for (device, runs) in &mut self.0 {
            for &(from, to) in other.runs(device) {
                let sides = runs.iter().flat_map(|r| [(r.0, r.1.min(from - 1)), (r.0.max(to + 1), r.1)]);
                *runs = sides.filter(|r| r.0 <= r.1).collect();
            }
        }
        self.0.retain(|_, runs| !runs.is_empty());
        self
    }

    /// The `n`th version of `device`, made on saves with all this in them,
    /// about to go up. It goes on with the run that has the `last`th, the
    /// last one of that device that went up: the counts in between are
    /// nobody's. Where these saves don't have that one a new run starts.
    pub fn go_on(mut self, device: &str, n: u64, last: u64) -> Known {
        let from = self.runs(device).iter().find(|r| r.1 >= last).map_or(n, |r| r.0);
        self.add(device, from, n);
        self.0.values_mut().for_each(|runs| drop(runs.drain(..runs.len().saturating_sub(KEPT))));
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(all: &[(&str, u64, u64)]) -> Known {
        let mut known = Known::default();
        all.iter().for_each(|(device, from, to)| known.add(device, *from, *to));
        known
    }

    #[test]
    fn counts_come_and_go() {
        // Runs that touch become one and a gap stays, in whatever order they are found.
        let all = [("a", 1, 2), ("a", 10, 11), ("b", 3, 3), ("a", 5, 8), ("a", 12, 12), ("a", 6, 7), ("c", 0, 0)];
        for first in 0..all.len() {
            let mut order = all;
            order.rotate_left(first);
            let mut k = known(&order);
            assert_eq!(k, known(&[("a", 1, 2), ("a", 5, 8), ("a", 10, 12), ("b", 3, 3)]));
            assert_eq!([4, 5, 8, 9, 12, 13].map(|n| k.has("a", n)), [false, true, true, false, true, false]);
            assert_eq!(k.between("a", 7, 11).collect::<Vec<_>>(), [7, 8, 10, 11]);
            k.join(&known(&[("a", 3, 9), ("d", 1, 1)]));
            assert_eq!((k.runs("a"), k.runs("d")), ([(1, 12)].as_slice(), [(1, 1)].as_slice()));
        }

        // What is left without others.
        let k = known(&[("a", 3, 9), ("a", 12, 12), ("b", 1, 4)]);
        for (others, left) in [
            (&[("a", 5, 6)][..], &[("a", 3, 4), ("a", 7, 9), ("a", 12, 12), ("b", 1, 4)][..]),
            (&[("a", 1, 3), ("a", 9, 20)], &[("a", 4, 8), ("b", 1, 4)]),
            (&[("a", 1, 2), ("a", 10, 11), ("c", 1, 9)], &[("a", 3, 9), ("a", 12, 12), ("b", 1, 4)]),
            (&[("a", 1, 12), ("b", 1, 9)], &[]),
        ] {
            assert_eq!(k.clone().without(&known(others)), known(left), "{others:?}");
        }

        // Whether one has more than another, up to a count.
        let (copy, later) = (known(&[("a", 1, 3), ("b", 7, 7)]), known(&[("a", 1, 5), ("b", 7, 9), ("c", 2, 2)]));
        for (one, other, device, n, has_more) in [
            (&later, &copy, "a", 4, true),
            (&later, &copy, "a", 3, false),
            (&later, &copy, "c", 2, true),
            (&later, &copy, "b", 7, false), // both leave open what was before the 7th
            (&known(&[("b", 6, 9)]), &copy, "b", 7, true),
            (&copy, &later, "a", 9, false),
            (&copy, &known(&[("a", 1, 1), ("a", 3, 3)]), "a", 3, true),
        ] {
            assert_eq!(one.has_more_than(other, device, n), has_more, "{one:?} and {other:?}, {device}{n}");
        }

        // The 5th version of a, after the `last` that went up.
        for (before, last, after) in [
            (&[("a", 1, 3), ("b", 2, 2)][..], 3, &[("a", 1, 5), ("b", 2, 2)][..]), // the 4th was put aside before it did
            (&[("a", 1, 3)], 4, &[("a", 1, 3), ("a", 5, 5)]),                      // it did, and these saves don't have it
            (&[], 0, &[("a", 5, 5)]),
        ] {
            let k = known(before).go_on("a", 5, last);
            assert_eq!((k.clone().go_on("a", 5, last), k), (known(after), known(after)), "also said twice: {before:?}");
        }
        // Only the latest runs are kept.
        let all: Vec<(&str, u64, u64)> = (1..=KEPT as u64 + 2).map(|n| ("a", 10 * n, 10 * n + 1)).chain([("b", 1, 2)]).collect();
        let kept = known(&all).go_on("a", 500, 499);
        assert_eq!((kept.runs("a").len(), kept.has("a", 31), kept.has("a", 40), kept.has("a", 500), kept.has("b", 1)), (KEPT, false, true, true, true));
    }

    #[test]
    fn how_it_is_written_and_read() {
        let k = known(&[("d-1", 1, 12), ("d-2", 4, 9), ("d-2", 11, 11)]);
        let json = serde_json::to_string(&k).unwrap();
        assert_eq!(json, r#"{"d-1":[[1,12]],"d-2":[[4,9],[11,11]]}"#);
        assert_eq!(serde_json::from_str::<Known>(&json).unwrap(), k);
        assert_eq!(serde_json::from_str::<Known>(r#"{"d-2":[[11,11],[7,9],[3,2],[4,8]],"d-1":[[1,12]]}"#).unwrap(), k);
        // A later one may write it differently.
        for later in [r#"{"a":7,"b":[[1,4]]}"#, r#"{"a":[[1,3,"x"],[5,9]],"b":[[1,4]]}"#, r#"{"a":{"from":1},"b":[[1,4]]}"#] {
            assert_eq!(serde_json::from_str::<Known>(later).unwrap(), known(&[("b", 1, 4)]), "{later}");
        }
        assert!(serde_json::from_str::<Known>("[1,2]").unwrap().is_empty());
    }
}
