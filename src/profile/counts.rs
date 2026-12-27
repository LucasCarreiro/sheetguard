use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;

const MAX_VALUES: usize = 1_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counts<K: Eq + Hash>(Option<HashMap<K, u64>>);

impl<K: Eq + Hash> Default for Counts<K> {
    fn default() -> Self {
        Self(Some(HashMap::new()))
    }
}

impl<K: Eq + Hash> Counts<K> {
    pub fn next_part(&self) -> Self {
        Self(self.0.as_ref().map(|_| HashMap::new()))
    }

    pub fn known(&self) -> Option<&HashMap<K, u64>> {
        self.0.as_ref()
    }

    pub fn give_up(&mut self) {
        self.0 = None;
    }

    pub fn add<Q>(&mut self, value: &Q)
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ToOwned<Owned = K> + ?Sized,
    {
        let Some(counts) = &mut self.0 else { return };
        if let Some(count) = counts.get_mut(value) {
            *count += 1;
        } else if counts.len() < MAX_VALUES {
            counts.insert(value.to_owned(), 1);
        } else {
            self.give_up();
        }
    }

    pub fn merge(&mut self, later: Self) {
        let (Some(counts), Some(later)) = (&mut self.0, later.0) else {
            self.give_up();
            return;
        };
        for (value, count) in later {
            *counts.entry(value).or_default() += count;
        }
        if counts.len() > MAX_VALUES {
            self.give_up();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(values: impl IntoIterator<Item = i64>) -> Counts<i64> {
        let mut counts = Counts::default();
        values.into_iter().for_each(|value| counts.add(&value));
        counts
    }

    #[test]
    fn gives_up_on_the_same_files_however_they_are_divided() {
        let limit = MAX_VALUES as i64;
        for (values, is_known) in [(limit, true), (limit + 1, false)] {
            assert_eq!(counts(0..values).known().is_some(), is_known);
            for cut in [0, 1, values / 2, values] {
                let mut divided = counts(0..cut);
                divided.merge(counts(cut..values));
                assert_eq!(divided.known().is_some(), is_known);
            }
        }
        let closed = counts(0..=limit);
        assert!(closed.next_part().known().is_none());
        let mut reopened = counts(0..3);
        reopened.merge(closed.next_part());
        assert!(reopened.known().is_none());
    }
}
