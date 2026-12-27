mod counts;
mod histogram;
mod sums;

use std::borrow::Cow;

use crate::contract::{Contract, TypeName};
use crate::date::Moment;
use crate::keys::{Fingerprinter, write_value};
use crate::layout::Binding;
use crate::number::Decimal;
use crate::range::Range;
use crate::row::{Row, Value};
pub use counts::Counts;
pub use histogram::{Gap, Histogram, Limit, largest_gap};
pub use sums::Sums;

const MAX_COUNTED_BYTES: usize = 100;
const UNREADABLE: u8 = 0;
const EMPTY: u8 = 1;
const READABLE: u8 = 2;

pub type NumberKey = (i128, u32);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Profile {
    pub columns: Vec<Option<ColumnProfile>>,
    pub digest: u128,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnProfile {
    pub field: usize,
    pub empty: u64,
    pub unreadable: u64,
    pub readable: u64,
    pub values: Values,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Values {
    Text {
        counts: Counts<String>,
        lengths: Histogram,
    },
    Number(Numbers),
    Moment(Option<Range<Moment>>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Numbers {
    pub counts: Counts<NumberKey>,
    pub sizes: Histogram,
    pub range: Option<Range<Decimal>>,
    pub sums: Sums,
}

impl Profile {
    pub fn new(contract: &Contract, bindings: &[Binding]) -> Self {
        let mut columns = vec![None; contract.columns.len()];
        for binding in bindings {
            let column = &contract.columns[binding.column];
            if column.is_compared {
                columns[binding.column] = Some(ColumnProfile::new(binding.field, column.type_name));
            }
        }
        Self { columns, digest: 0 }
    }

    pub fn next_part(&self) -> Self {
        let columns = self.columns.iter();
        Self {
            columns: columns
                .map(|column| column.as_ref().map(ColumnProfile::next_part))
                .collect(),
            digest: 0,
        }
    }

    pub fn add<'a>(
        &mut self,
        row: &Row,
        fingerprinter: &Fingerprinter,
        key: &mut Vec<u8>,
        shown: impl Fn(usize) -> Cow<'a, str>,
    ) {
        key.clear();
        for (index, column) in self.columns.iter_mut().enumerate() {
            let Some(column) = column else { continue };
            if let Some(value) = row.value(index) {
                key.push(READABLE);
                write_value(value, key);
                column.readable += 1;
                column.values.add(value);
            } else if row.is_empty(index) {
                key.push(EMPTY);
                column.empty += 1;
            } else {
                key.push(UNREADABLE);
                write_value(Value::Text(&shown(column.field)), key);
                column.unreadable += 1;
            }
        }
        self.digest = self
            .digest
            .wrapping_add(fingerprinter.read(key).as_number());
    }

    pub fn merge(&mut self, later: Self) {
        self.digest = self.digest.wrapping_add(later.digest);
        for (column, later) in self.columns.iter_mut().zip(later.columns) {
            if let (Some(column), Some(later)) = (column, later) {
                column.merge(later);
            }
        }
    }
}

impl ColumnProfile {
    fn new(field: usize, type_name: TypeName) -> Self {
        Self {
            field,
            empty: 0,
            unreadable: 0,
            readable: 0,
            values: match type_name {
                TypeName::Text => Values::Text {
                    counts: Counts::default(),
                    lengths: Histogram::default(),
                },
                TypeName::Integer | TypeName::Decimal => Values::Number(Numbers::default()),
                TypeName::Date | TypeName::Datetime => Values::Moment(None),
            },
        }
    }

    fn next_part(&self) -> Self {
        Self {
            field: self.field,
            empty: 0,
            unreadable: 0,
            readable: 0,
            values: match &self.values {
                Values::Text { counts, .. } => Values::Text {
                    counts: counts.next_part(),
                    lengths: Histogram::default(),
                },
                Values::Number(numbers) => Values::Number(Numbers {
                    counts: numbers.counts.next_part(),
                    ..Numbers::default()
                }),
                Values::Moment(_) => Values::Moment(None),
            },
        }
    }

    pub fn cells(&self) -> u64 {
        self.empty + self.unreadable + self.readable
    }

    fn merge(&mut self, later: Self) {
        self.empty += later.empty;
        self.unreadable += later.unreadable;
        self.readable += later.readable;
        self.values.merge(later.values);
    }
}

impl Values {
    fn add(&mut self, value: Value<'_>) {
        match (self, value) {
            (Self::Text { counts, lengths }, Value::Text(text)) => {
                if text.len() <= MAX_COUNTED_BYTES {
                    counts.add(text);
                } else {
                    counts.give_up();
                }
                lengths.add(Decimal::from(text.chars().count() as i64));
            }
            (Self::Number(numbers), Value::Number(number)) => numbers.add(number),
            (Self::Moment(range), Value::Moment(moment)) => Range::widen(range, moment),
            _ => {}
        }
    }

    fn merge(&mut self, later: Self) {
        match (self, later) {
            (
                Self::Text { counts, lengths },
                Self::Text {
                    counts: later_counts,
                    lengths: later_lengths,
                },
            ) => {
                counts.merge(later_counts);
                lengths.merge(later_lengths);
            }
            (Self::Number(numbers), Self::Number(later)) => {
                numbers.counts.merge(later.counts);
                numbers.sizes.merge(later.sizes);
                Range::merge(&mut numbers.range, later.range);
                numbers.sums.merge(&later.sums);
            }
            (Self::Moment(range), Self::Moment(later)) => Range::merge(range, later),
            _ => {}
        }
    }
}

impl Numbers {
    fn add(&mut self, number: Decimal) {
        self.counts.add(&number.key());
        self.sizes.add(number);
        Range::widen(&mut self.range, number);
        self.sums.add(number);
    }
}
