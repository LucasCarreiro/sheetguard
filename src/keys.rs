mod entry;
mod table;
mod unique;

use std::hash::{BuildHasher, RandomState};
use std::io::{self, BufRead};

use crate::check::{Checked, Options, Terms, check_rows};
use crate::contract::{Contract, Reference, UnknownColumn, find_column};
use crate::input::Input;
use crate::row::{Row, Value, ValueType};
pub use entry::Entry;
pub use table::KeyTable;
pub use unique::UniqueKeys;

pub const KEY_MEMORY: usize = 256 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Fingerprint {
    index: u64,
    check: u64,
}

impl Fingerprint {
    pub fn as_number(self) -> u128 {
        u128::from(self.index) << 64 | u128::from(self.check)
    }
}

#[derive(Debug, Default)]
pub struct Fingerprinter([RandomState; 2]);

impl Fingerprinter {
    pub fn read(&self, key: &[u8]) -> Fingerprint {
        let [index, check] = self.0.each_ref().map(|hasher| hasher.hash_one(key));
        Fingerprint { index, check }
    }
}

pub fn write_key(row: &Row, columns: &[usize], key: &mut Vec<u8>) -> Option<()> {
    key.clear();
    for &column in columns {
        write_value(row.value(column)?, key);
    }
    Some(())
}

pub fn write_value(value: Value<'_>, key: &mut Vec<u8>) {
    match value {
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
            key.extend_from_slice(&moment.nanosecond.to_le_bytes());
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

#[derive(Debug)]
pub struct KeySet {
    fingerprinter: Fingerprinter,
    keys: KeyTable,
}

impl KeySet {
    pub fn read(
        input: Input<impl BufRead + Send>,
        contract: &Contract,
        reference: &Reference,
        options: Options,
    ) -> Result<Self, ReferenceError> {
        let mut columns = Vec::with_capacity(reference.key.len());
        for part in &reference.key {
            let column = find_column(&contract.columns, &part.name)?;
            let found = contract.columns[column].value_type();
            if found != part.value_type {
                return Err(ReferenceError::OtherType {
                    column: part.name.clone(),
                    found,
                    expected: part.value_type,
                });
            }
            columns.push(column);
        }
        let fingerprinter = Fingerprinter::default();
        let terms = Terms {
            contract,
            references: &[],
            options: Options {
                samples: 0,
                strict: false,
                ..options
            },
            wanted: Some(WantedKeys {
                columns: &columns,
                fingerprinter: &fingerprinter,
            }),
            profiler: None,
        };
        let Checked { report, keys, .. } = check_rows(input, terms)?;
        if report.passed() {
            Ok(Self {
                fingerprinter,
                keys,
            })
        } else {
            Err(ReferenceError::Broken)
        }
    }

    pub fn contains(&self, key: &[u8]) -> bool {
        self.keys.contains(self.fingerprinter.read(key))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct WantedKeys<'a> {
    pub columns: &'a [usize],
    pub fingerprinter: &'a Fingerprinter,
}
