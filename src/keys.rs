use std::collections::hash_map::{Entry, RandomState};
use std::collections::{HashMap, HashSet};
use std::hash::BuildHasher;
use std::io::{self, BufRead};

use crate::check::{Options, check_rows};
use crate::contract::{Contract, Reference, UnknownColumn, find_column};
use crate::row::{Row, Value, ValueType};

type Fingerprint = [u64; 2];

#[derive(Debug, Default)]
struct Fingerprinter([RandomState; 2]);

impl Fingerprinter {
    fn read(&self, key: &[u8]) -> Fingerprint {
        self.0.each_ref().map(|hasher| hasher.hash_one(key))
    }
}

pub fn write_key(row: &Row, columns: &[usize], key: &mut Vec<u8>) -> Option<()> {
    key.clear();
    for &column in columns {
        match row.value(column)? {
            Value::Text(text) => {
                key.extend_from_slice(&text.len().to_le_bytes());
                key.extend_from_slice(text.as_bytes());
            }
            Value::Number(number) => {
                let (units, scale) = number.key();
                key.extend_from_slice(&units.to_le_bytes());
                key.extend_from_slice(&scale.to_le_bytes());
            }
            Value::Moment(moment) => {
                key.extend_from_slice(&moment.year.to_le_bytes());
                key.extend_from_slice(&[
                    moment.month,
                    moment.day,
                    moment.hour,
                    moment.minute,
                    moment.second,
                ]);
            }
        }
    }
    Some(())
}

#[derive(Debug, Default)]
pub struct SeenKeys {
    fingerprinter: Fingerprinter,
    first_lines: HashMap<Fingerprint, u64>,
}

impl SeenKeys {
    pub fn first_line(&mut self, key: &[u8], line: u64) -> Option<u64> {
        match self.first_lines.entry(self.fingerprinter.read(key)) {
            Entry::Occupied(entry) => Some(*entry.get()),
            Entry::Vacant(entry) => {
                entry.insert(line);
                None
            }
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ReferenceError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    UnknownColumn(#[from] UnknownColumn),
    #[error("column `{column}` is {found}, but it is compared with {expected}")]
    OtherType {
        column: String,
        found: ValueType,
        expected: ValueType,
    },
    #[error("the file does not meet its own contract")]
    Broken,
}

#[derive(Debug, Default)]
pub struct KeySet {
    fingerprinter: Fingerprinter,
    keys: HashSet<Fingerprint>,
}

impl KeySet {
    pub fn read(
        input: impl BufRead,
        contract: &Contract,
        reference: &Reference,
    ) -> Result<Self, ReferenceError> {
        let mut columns = Vec::with_capacity(reference.key.len());
        for part in &reference.key {
            let column = find_column(&contract.columns, &part.name)?;
            let found = contract.columns[column].value_type;
            if found != part.value_type {
                return Err(ReferenceError::OtherType {
                    column: part.name.clone(),
                    found,
                    expected: part.value_type,
                });
            }
            columns.push(column);
        }
        let options = Options {
            samples: 0,
            strict: false,
        };
        let mut set = Self::default();
        let mut key = Vec::new();
        let report = check_rows(input, contract, &[], options, |row| {
            if write_key(row, &columns, &mut key).is_some() {
                set.keys.insert(set.fingerprinter.read(&key));
            }
        })?;
        if report.passed() {
            Ok(set)
        } else {
            Err(ReferenceError::Broken)
        }
    }

    pub fn contains(&self, key: &[u8]) -> bool {
        self.keys.contains(&self.fingerprinter.read(key))
    }
}
