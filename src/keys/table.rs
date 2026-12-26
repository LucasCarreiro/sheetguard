use super::Fingerprint;

const SLOTS: usize = 2_048;
const MOST_KEYS: usize = SLOTS / 16 * 13;
const MAX_DEPTH: u32 = 24;
const EMPTY: u64 = 0;

pub const SEGMENT_BYTES: usize = SLOTS * size_of::<Slot>();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    New,
    Taken { first: u64 },
    Full,
}

#[derive(Debug, Clone, Copy, Default)]
struct Slot {
    key: Fingerprint,
    position: u64,
}

#[derive(Debug)]
struct Segment {
    depth: u32,
    keys: usize,
    slots: Vec<Slot>,
}

#[derive(Debug)]
pub struct KeyTable {
    depth: u32,
    directory: Vec<u32>,
    segments: Vec<Segment>,
    most_segments: usize,
    divided: Vec<Slot>,
}

impl Default for KeyTable {
    fn default() -> Self {
        Self::within(usize::MAX)
    }
}

impl KeyTable {
    pub fn within(memory: usize) -> Self {
        Self {
            depth: 0,
            directory: vec![0],
            segments: vec![Segment::new(0)],
            most_segments: (memory / SEGMENT_BYTES).max(1),
            divided: Vec::new(),
        }
    }

    pub fn insert(&mut self, key: Fingerprint, position: u64) -> Place {
        loop {
            let can_split = self.segments.len() < self.most_segments;
            let at = self.segment_of(key);
            let segment = &mut self.segments[at];
            let slot = segment.find(key);
            if segment.slots[slot].position != EMPTY {
                return Place::Taken {
                    first: segment.slots[slot].position,
                };
            }
            if segment.keys < MOST_KEYS {
                segment.slots[slot] = Slot { key, position };
                segment.keys += 1;
                return Place::New;
            }
            if !can_split || segment.depth == MAX_DEPTH {
                return Place::Full;
            }
            self.split(at, key);
        }
    }

    pub fn contains(&self, key: Fingerprint) -> bool {
        let segment = &self.segments[self.segment_of(key)];
        segment.slots[segment.find(key)].position != EMPTY
    }

    fn segment_of(&self, key: Fingerprint) -> usize {
        self.directory[leading_bits(key, self.depth)] as usize
    }

    fn split(&mut self, at: usize, key: Fingerprint) {
        if self.segments[at].depth == self.depth {
            self.directory = self.directory.iter().flat_map(|&at| [at, at]).collect();
            self.depth += 1;
        }
        let depth = self.segments[at].depth + 1;
        let other = self.segments.len();
        self.divided.clone_from(&self.segments[at].slots);
        self.segments[at].empty(depth);
        self.segments.push(Segment::new(depth));
        for slot in &self.divided {
            if slot.position != EMPTY {
                let goes_to_other = leading_bits(slot.key, depth) % 2 == 1;
                self.segments[if goes_to_other { other } else { at }].add(*slot);
            }
        }
        let half = 1 << (self.depth - depth);
        let start = leading_bits(key, depth - 1) * 2 * half;
        self.directory[start + half..start + 2 * half].fill(other as u32);
    }
}

impl Segment {
    fn new(depth: u32) -> Self {
        Self {
            depth,
            keys: 0,
            slots: vec![Slot::default(); SLOTS],
        }
    }

    fn empty(&mut self, depth: u32) {
        self.depth = depth;
        self.keys = 0;
        self.slots.fill(Slot::default());
    }

    fn add(&mut self, slot: Slot) {
        let free = self.find(slot.key);
        self.slots[free] = slot;
        self.keys += 1;
    }

    fn find(&self, key: Fingerprint) -> usize {
        let mut at = key.index as usize % SLOTS;
        while self.slots[at].position != EMPTY && self.slots[at].key != key {
            at = (at + 1) % SLOTS;
        }
        at
    }
}

fn leading_bits(key: Fingerprint, count: u32) -> usize {
    key.index.checked_shr(u64::BITS - count).unwrap_or(0) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn key(number: u64) -> Fingerprint {
        let mixed = (number ^ (number >> 31)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        Fingerprint {
            index: mixed ^ (mixed >> 29),
            check: number,
        }
    }

    #[test]
    fn remembers_the_first_position_of_every_key() {
        let mut table = KeyTable::within(usize::MAX);
        let mut expected = HashMap::new();
        for position in 1..=200_000_u64 {
            let number = position.wrapping_mul(position) % 99_991;
            let first = *expected.entry(number).or_insert(position);
            let place = if first == position {
                Place::New
            } else {
                Place::Taken { first }
            };
            assert_eq!(table.insert(key(number), position), place);
        }
        assert!(table.segments.len() > 16);
        for number in 0..99_991 {
            assert_eq!(table.contains(key(number)), expected.contains_key(&number));
        }
    }

    #[test]
    fn stops_growing_at_the_limit_and_never_takes_a_refused_key_later() {
        let memory = 10 * SEGMENT_BYTES;
        let mut table = KeyTable::within(memory);
        let places: Vec<Place> = (1..=40_000)
            .map(|number| table.insert(key(number), number))
            .collect();
        assert_eq!(table.segments.len(), 10);
        let refused = places.iter().filter(|place| **place == Place::Full).count();
        assert_eq!(refused, 40_000 - 10 * MOST_KEYS);
        for (number, place) in (1..).zip(places) {
            let again = match place {
                Place::New => Place::Taken { first: number },
                other => other,
            };
            assert_eq!(table.insert(key(number), 1_000_000), again);
        }
    }

    #[test]
    fn gives_up_on_keys_that_no_split_can_separate() {
        let mut table = KeyTable::within(usize::MAX);
        let same_index = |check| Fingerprint { index: 7, check };
        let places = (1..=3_000).map(|check| table.insert(same_index(check), check));
        assert_eq!(
            places.filter(|place| *place == Place::New).count(),
            MOST_KEYS
        );
    }
}
