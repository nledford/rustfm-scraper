use std::collections::HashSet;

use crate::domain::{Scrobble, Stats};

/// A collection of scrobbles with the history invariants applied: newest
/// first, and duplicate scrobbles removed.
#[derive(Clone, Debug, Default)]
pub struct History {
    scrobbles: Vec<Scrobble>,
}

impl History {
    pub fn new(mut scrobbles: Vec<Scrobble>) -> Self {
        sort_and_deduplicate(&mut scrobbles);
        Self { scrobbles }
    }

    pub fn append(&mut self, scrobbles: impl IntoIterator<Item = Scrobble>) {
        self.scrobbles.extend(scrobbles);
        sort_and_deduplicate(&mut self.scrobbles);
    }

    pub fn generate_stats(&self) -> Stats {
        Stats::new(&self.scrobbles)
    }

    pub fn most_recent(&self) -> Option<&Scrobble> {
        self.scrobbles.first()
    }

    pub fn total_saved_scrobbles(&self) -> i32 {
        self.scrobbles.len() as i32
    }

    pub fn as_slice(&self) -> &[Scrobble] {
        &self.scrobbles
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Scrobble> {
        self.scrobbles.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.scrobbles.is_empty()
    }

    pub fn len(&self) -> usize {
        self.scrobbles.len()
    }
}

impl<'a> IntoIterator for &'a History {
    type Item = &'a Scrobble;
    type IntoIter = std::slice::Iter<'a, Scrobble>;

    fn into_iter(self) -> Self::IntoIter {
        self.scrobbles.iter()
    }
}

fn sort_and_deduplicate(scrobbles: &mut Vec<Scrobble>) {
    scrobbles.sort_unstable_by_key(|scrobble| scrobble.timestamp_utc);
    let mut seen = HashSet::with_capacity(scrobbles.len());
    scrobbles.retain(|scrobble| seen.insert(scrobble.calculate_hash()));
    scrobbles.reverse();
}
