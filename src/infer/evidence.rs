use std::collections::BTreeMap;
use std::io;

use crate::keys::{Entry, Fingerprinter, UniqueKeys};
use crate::number::Decimal;

use super::shape::Shape;

const MAX_CHOICES: usize = 20;
const MAX_CHOICE_BYTES: usize = 60;
const FEWEST_REPEATS: u64 = 5;
const FEWEST_CODES: usize = 3;
const FEWEST_KEYS: u64 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range<T> {
    pub min: T,
    pub max: T,
}

impl<T: Copy + Ord> Range<T> {
    pub fn widen(range: &mut Option<Self>, value: T) {
        *range = Some(match *range {
            None => Self {
                min: value,
                max: value,
            },
            Some(Self { min, max }) => Self {
                min: min.min(value),
                max: max.max(value),
            },
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decimals {
    Always(u32),
    UpTo(u32),
}

impl Decimals {
    pub fn seen(self) -> Self {
        match self {
            Self::Always(limit) | Self::UpTo(limit) => Self::UpTo(limit),
        }
    }

    fn widen(decimals: &mut Option<Self>, scale: u32) {
        *decimals = Some(match *decimals {
            None => Self::Always(scale),
            Some(Self::Always(known)) if known == scale => Self::Always(scale),
            Some(Self::Always(known) | Self::UpTo(known)) => Self::UpTo(known.max(scale)),
        });
    }
}

#[derive(Debug, Clone, Default)]
pub struct NumberEvidence {
    pub range: Option<Range<Decimal>>,
    pub decimals: Option<Decimals>,
}

impl NumberEvidence {
    pub fn add(&mut self, number: Decimal) {
        Range::widen(&mut self.range, number);
        Decimals::widen(&mut self.decimals, number.scale());
    }
}

#[derive(Debug)]
pub struct TextEvidence {
    pub longest: usize,
    count: u64,
    shape: Option<Shape>,
    choices: Option<BTreeMap<String, u64>>,
}

impl Default for TextEvidence {
    fn default() -> Self {
        Self {
            longest: 0,
            count: 0,
            shape: None,
            choices: Some(BTreeMap::new()),
        }
    }
}

impl TextEvidence {
    pub fn add(&mut self, text: &str) {
        self.add_many(text, 1);
    }

    pub fn add_many(&mut self, text: &str, times: u64) {
        self.longest = self.longest.max(text.chars().count());
        if self.count == 0 {
            self.shape = Shape::of(text);
        } else if self.shape.as_mut().is_some_and(|shape| !shape.widen(text)) {
            self.shape = None;
        }
        self.count += times;

        let Some(choices) = &mut self.choices else {
            return;
        };
        if let Some(count) = choices.get_mut(text) {
            *count += times;
        } else if choices.len() < MAX_CHOICES && text.len() <= MAX_CHOICE_BYTES {
            choices.insert(text.to_owned(), times);
        } else {
            self.choices = None;
        }
    }

    pub fn shape(&self) -> Option<&Shape> {
        self.shape.as_ref()
    }

    pub fn pattern(&self) -> Option<String> {
        let is_varied = self
            .choices
            .as_ref()
            .is_none_or(|choices| choices.len() >= FEWEST_CODES);
        self.shape.as_ref().filter(|_| is_varied)?.pattern()
    }

    pub fn closed_list(&self) -> Option<Vec<String>> {
        let choices = self.choices.as_ref()?;
        let all_repeat = choices.values().all(|count| *count >= FEWEST_REPEATS);
        (choices.len() > 1 && all_repeat).then(|| choices.keys().cloned().collect())
    }
}

#[derive(Debug)]
pub struct KeyEvidence {
    fingerprinter: Fingerprinter,
    entry: Entry,
    seen: io::Result<Option<UniqueKeys>>,
    count: u64,
}

impl KeyEvidence {
    pub fn new(memory: usize) -> Self {
        Self {
            fingerprinter: Fingerprinter::default(),
            entry: Entry::default(),
            seen: Ok(Some(UniqueKeys::new(memory))),
            count: 0,
        }
    }

    pub fn add(&mut self, key: &[u8]) {
        self.count += 1;
        let Ok(Some(keys)) = &mut self.seen else {
            return;
        };
        self.entry.set(self.fingerprinter.read(key), self.count);
        match keys.first_position(&self.entry) {
            Ok(None) => {}
            Ok(Some(_)) => self.seen = Ok(None),
            Err(error) => self.seen = Err(error),
        }
    }

    pub fn never_repeats(self) -> io::Result<bool> {
        let Some(keys) = self.seen? else {
            return Ok(false);
        };
        let mut repeats = false;
        keys.finish(&mut |_, _| repeats = true)?;
        Ok(!repeats && self.count >= FEWEST_KEYS)
    }
}
