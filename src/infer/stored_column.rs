use std::io;

use crate::date::Moment;
use crate::row::Value;
use crate::table::{Cell, Field, StoredType};

use super::draft::{ColumnDraft, KindDraft};
use super::evidence::{Decimals, KeyEvidence, NumberEvidence, TextEvidence};
use crate::range::Range;

#[derive(Debug)]
pub struct StoredColumn {
    empty: u64,
    text: TextEvidence,
    numbers: NumberEvidence,
    moments: Option<Range<Moment>>,
    keys: Option<KeyEvidence>,
    problem: Option<String>,
}

impl StoredColumn {
    pub fn new(field: &Field, key_memory: usize) -> Self {
        let can_be_key = matches!(field.stored, StoredType::Text | StoredType::WholeNumber);
        Self {
            empty: 0,
            text: TextEvidence::default(),
            numbers: NumberEvidence::default(),
            moments: None,
            keys: can_be_key.then(|| KeyEvidence::new(key_memory)),
            problem: None,
        }
    }

    pub fn add(&mut self, cell: &Cell, row: u64) {
        match cell.value() {
            Ok(None) => self.empty += 1,
            Ok(Some(Value::Text(text))) if text.trim().is_empty() => self.empty += 1,
            Ok(Some(Value::Text(text))) => {
                if let Some(keys) = &mut self.keys {
                    keys.add(text.as_bytes());
                }
                self.text.add(text);
            }
            Ok(Some(Value::Number(number))) => {
                if let Some(keys) = &mut self.keys {
                    keys.add(&number.key().0.to_le_bytes());
                }
                self.numbers.add(number);
            }
            Ok(Some(Value::Moment(moment))) => Range::widen(&mut self.moments, moment),
            Err(violation) => {
                self.problem.get_or_insert_with(|| {
                    let note = violation.note().unwrap_or_default();
                    format!("row {row} cannot be read: {note}")
                });
            }
        }
    }

    pub fn into_draft(self, field: &Field) -> io::Result<Result<ColumnDraft, String>> {
        if let Some(problem) = self.problem {
            return Ok(Err(problem));
        }
        let kind = match field.stored {
            StoredType::Text | StoredType::Nothing => KindDraft::text(&self.text),
            StoredType::Boolean => KindDraft::Text {
                pattern: None,
                one_of: Some(vec!["false".to_owned(), "true".to_owned()]),
                longest: 0,
            },
            StoredType::WholeNumber => KindDraft::Integer(self.numbers.range),
            StoredType::Decimal => KindDraft::Decimal(NumberEvidence {
                decimals: field.scale.map(Decimals::Always),
                ..self.numbers
            }),
            StoredType::FloatingPoint => KindDraft::Decimal(NumberEvidence {
                decimals: self.numbers.decimals.map(Decimals::seen),
                ..self.numbers
            }),
            StoredType::Date => date("YYYY-MM-DD", false, self.moments),
            StoredType::Datetime => date("YYYY-MM-DD hh:mm:ss", true, self.moments),
            StoredType::Nested | StoredType::Other(_) => {
                return Ok(Err(format!("a contract cannot describe {}", field.stored)));
            }
        };
        let is_identifier = match &kind {
            KindDraft::Integer(_) => true,
            KindDraft::Text { pattern, .. } => pattern.is_some(),
            _ => false,
        };
        let could_be_key = match self.keys {
            Some(keys) if is_identifier && self.empty == 0 => keys.never_repeats()?,
            _ => false,
        };
        Ok(Ok(ColumnDraft {
            name: field.name.clone(),
            empty: self.empty,
            could_be_key,
            kind,
        }))
    }
}

fn date(format: &str, has_time: bool, range: Option<Range<Moment>>) -> KindDraft {
    KindDraft::Date {
        format: format.to_owned(),
        has_time,
        range,
        other_format: None,
    }
}
