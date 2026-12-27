use crate::date::Moment;
use crate::profile::{ColumnProfile, Values};
use crate::range::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub position: usize,
    pub cells: u64,
    pub empty: u64,
    pub unreadable: u64,
    pub values: Described,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Described {
    Nothing,
    Text {
        different: Option<usize>,
        median_length: String,
    },
    Numbers {
        different: Option<usize>,
        min: String,
        median: String,
        mean: Option<String>,
        max: String,
    },
    Period {
        first: String,
        last: String,
    },
}

impl Summary {
    pub fn of(profile: &ColumnProfile) -> Self {
        Self {
            position: profile.field + 1,
            cells: profile.cells(),
            empty: profile.empty,
            unreadable: profile.unreadable,
            values: Described::of(profile).unwrap_or(Described::Nothing),
        }
    }
}

impl Described {
    fn of(profile: &ColumnProfile) -> Option<Self> {
        Some(match &profile.values {
            Values::Text { counts, lengths } => Self::Text {
                different: counts.known().map(|counts| counts.len()),
                median_length: lengths.median()?,
            },
            Values::Number(numbers) => {
                let Range { min, max } = numbers.range?;
                Self::Numbers {
                    different: numbers.counts.known().map(|counts| counts.len()),
                    min: min.without_trailing_zeros().to_string(),
                    median: numbers.sizes.median()?,
                    mean: numbers
                        .sums
                        .mean(profile.readable)
                        .map(|mean| mean.to_string()),
                    max: max.without_trailing_zeros().to_string(),
                }
            }
            Values::Moment(range) => {
                let Range { min, max } = (*range)?;
                Self::Period {
                    first: shown(min),
                    last: shown(max),
                }
            }
        })
    }
}

fn shown(moment: Moment) -> String {
    if moment == moment.date() {
        moment.iso_date_text()
    } else {
        moment.iso_datetime_text()
    }
}
