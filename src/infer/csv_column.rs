use std::collections::BTreeSet;
use std::io;

use crate::date::Moment;
use crate::number::{Decimal, NumberFormat};

use super::draft::{ColumnDraft, KindDraft};
use super::evidence::{KeyEvidence, NumberEvidence, TextEvidence};
use super::notation::{DateLayout, NUMBER_FORMATS, Notation, StartsWith};
use crate::range::Range;

pub const NULL_MARKERS: [&str; 11] = [
    "-", "NULL", "null", "N/A", "n/a", "#N/A", "NaN", "nan", "\\N", "NA", "None",
];
const MARKERS_THAT_CAN_BE_WORDS: [&str; 2] = ["NA", "None"];
const SHORTEST_NUMERIC_CODE: usize = 10;

#[derive(Debug)]
struct NumberTrial {
    format: usize,
    is_whole: bool,
    evidence: NumberEvidence,
}

#[derive(Debug)]
struct DateTrial {
    layout: usize,
    range: Option<Range<Moment>>,
}

#[derive(Debug)]
pub struct CsvColumn {
    empty: u64,
    markers: [u64; NULL_MARKERS.len()],
    numbers: Vec<NumberTrial>,
    dates: Vec<DateTrial>,
    text: TextEvidence,
    keys: KeyEvidence,
    has_leading_zeros: bool,
    has_signs: bool,
    separated_number: Option<String>,
}

impl CsvColumn {
    pub fn new(layouts: &[DateLayout], key_memory: usize) -> Self {
        let numbers = (0..NUMBER_FORMATS.len()).map(|format| NumberTrial {
            format,
            is_whole: true,
            evidence: NumberEvidence::default(),
        });
        let dates = (0..layouts.len()).map(|layout| DateTrial {
            layout,
            range: None,
        });
        Self {
            empty: 0,
            markers: [0; NULL_MARKERS.len()],
            numbers: numbers.collect(),
            dates: dates.collect(),
            text: TextEvidence::default(),
            keys: KeyEvidence::new(key_memory),
            has_leading_zeros: false,
            has_signs: false,
            separated_number: None,
        }
    }

    pub fn add(&mut self, text: &str, layouts: &[DateLayout]) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            self.empty += 1;
            return;
        }
        if let Some(marker) = NULL_MARKERS.iter().position(|marker| *marker == trimmed) {
            self.markers[marker] += 1;
            if text != trimmed {
                self.text.add(text);
            }
            return;
        }
        self.keys.add(text.as_bytes());
        self.text.add(text);
        self.add_number(text);
        self.dates
            .retain_mut(|trial| match layouts[trial.layout].read(text) {
                Some(moment) => {
                    Range::widen(&mut trial.range, moment);
                    true
                }
                None => false,
            });
    }

    fn add_number(&mut self, text: &str) {
        if self.numbers.is_empty() {
            return;
        }
        let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text);
        self.has_signs |= unsigned.len() < text.len();
        if unsigned.bytes().all(|byte| byte.is_ascii_digit()) {
            self.has_leading_zeros |= unsigned.len() > 1 && unsigned.starts_with('0');
            match NumberFormat::PLAIN.parse(text) {
                Ok(number) => self.add_to_every_format(number),
                Err(_) => self.numbers.clear(),
            }
            return;
        }
        self.numbers.retain_mut(|trial| {
            let format = &NUMBER_FORMATS[trial.format];
            match format.parse(text) {
                Ok(number) => {
                    trial.is_whole &= !text.contains(format.decimal);
                    trial.evidence.add(number);
                    true
                }
                Err(_) => false,
            }
        });
        if self.separated_number.is_none() && !self.numbers.is_empty() {
            self.separated_number = Some(text.to_owned());
        }
    }

    fn add_to_every_format(&mut self, number: Decimal) {
        for trial in &mut self.numbers {
            trial.evidence.add(number);
        }
    }

    pub fn date_layouts(&self) -> impl Iterator<Item = usize> {
        self.dates
            .iter()
            .filter(|trial| trial.range.is_some())
            .map(|trial| trial.layout)
    }

    pub fn numbers_in(&self, format: usize) -> Option<&NumberEvidence> {
        self.number_trial(format).map(|trial| &trial.evidence)
    }

    fn number_trial(&self, format: usize) -> Option<&NumberTrial> {
        if self.date_layouts().next().is_some() || self.is_code() {
            return None;
        }
        self.numbers
            .iter()
            .find(|trial| trial.format == format && trial.evidence.range.is_some())
    }

    fn is_code(&self) -> bool {
        let digits = self.text.shape().and_then(|shape| shape.digits_only());
        let is_zero_padded = self.has_leading_zeros && !self.numbers.is_empty();
        is_zero_padded || digits.is_some_and(|length| length >= SHORTEST_NUMERIC_CODE)
    }

    pub fn separated_number(&self) -> Option<&str> {
        self.separated_number.as_deref()
    }

    pub fn null_markers(&self, notation: &Notation) -> impl Iterator<Item = usize> {
        let words_do_not_fit = self.date_layouts().next().is_some()
            || self.numbers_in(notation.numbers).is_some()
            || self.is_code()
            || self.text.shape().is_some_and(|shape| shape.has_digits())
                && self.text.pattern().is_some();
        (0..NULL_MARKERS.len()).filter(move |&marker| {
            let is_a_word = MARKERS_THAT_CAN_BE_WORDS.contains(&NULL_MARKERS[marker]);
            self.markers[marker] > 0 && (words_do_not_fit || !is_a_word)
        })
    }

    pub fn into_draft(
        mut self,
        name: String,
        notation: &Notation,
        layouts: &[DateLayout],
        nulls: &BTreeSet<usize>,
    ) -> io::Result<ColumnDraft> {
        let is_whole = self
            .number_trial(notation.numbers)
            .is_some_and(|trial| trial.is_whole);
        let strict_kind = self
            .date_draft(notation, layouts)
            .or_else(|| self.number_draft(notation));
        let mut empty = self.empty;
        let mut has_marker_text = false;
        for (marker, &count) in self.markers.iter().enumerate() {
            if nulls.contains(&marker) {
                empty += count;
            } else if count > 0 {
                has_marker_text = true;
                self.text.add_many(NULL_MARKERS[marker], count);
            }
        }
        let kind = strict_kind.unwrap_or_else(|| KindDraft::text(&self.text));
        let is_identifier = match &kind {
            KindDraft::Integer(_) => is_whole && !self.has_signs && self.separated_number.is_none(),
            KindDraft::Text { pattern, .. } => pattern.is_some(),
            _ => false,
        };
        let could_be_key =
            is_identifier && empty == 0 && !has_marker_text && self.keys.never_repeats()?;
        Ok(ColumnDraft {
            name,
            empty,
            could_be_key,
            kind,
        })
    }

    fn date_draft(&self, notation: &Notation, layouts: &[DateLayout]) -> Option<KindDraft> {
        let order = |trial: &&DateTrial| layouts[trial.layout].order;
        let trials = || self.dates.iter().filter(|trial| trial.range.is_some());
        let preferred = notation.preferred_order.unwrap_or(StartsWith::Day);
        let chosen = trials()
            .find(|trial| order(trial) == preferred)
            .or_else(|| trials().next())?;
        let other = trials().find(|trial| trial.layout != chosen.layout);
        let layout = &layouts[chosen.layout];
        Some(KindDraft::Date {
            format: layout.pattern.to_string(),
            has_time: layout.has_time,
            range: chosen.range,
            other_format: other
                .filter(|_| notation.preferred_order.is_none())
                .map(|trial| layouts[trial.layout].pattern.to_string()),
        })
    }

    fn number_draft(&self, notation: &Notation) -> Option<KindDraft> {
        let trial = self.number_trial(notation.numbers)?;
        let evidence = trial.evidence.clone();
        Some(if trial.is_whole {
            KindDraft::Integer(evidence.range)
        } else {
            KindDraft::Decimal(evidence)
        })
    }
}
