mod csv_file;
mod merge;
mod parquet_file;
mod plan;
mod rows;
mod workers;

use std::io::{self, BufRead};
use std::num::NonZeroUsize;
use std::thread::available_parallelism;

use crate::contract::{Contract, Reference, Severity};
use crate::input::Input;
use crate::keys::{Fingerprinter, KEY_MEMORY, KeySet, KeyTable, WantedKeys};
use crate::profile::Profile;
use crate::report::{Report, Stop};

const BLOCK_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub samples: usize,
    pub strict: bool,
    pub threads: NonZeroUsize,
    pub key_memory: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            samples: 5,
            strict: false,
            threads: available_parallelism().unwrap_or(NonZeroUsize::MIN),
            key_memory: KEY_MEMORY,
        }
    }
}

impl Options {
    fn severity(self, declared: Severity) -> Severity {
        if self.strict {
            Severity::Error
        } else {
            declared
        }
    }
}

#[derive(Debug)]
pub struct Checker {
    contract: Contract,
    references: Vec<KeySet>,
    options: Options,
}

impl Checker {
    pub fn new<E>(
        contract: Contract,
        options: Options,
        load: impl FnMut(&Reference) -> Result<KeySet, E>,
    ) -> Result<Self, E> {
        let references = contract
            .references
            .iter()
            .map(load)
            .collect::<Result<_, _>>()?;
        Ok(Self {
            contract,
            references,
            options,
        })
    }

    pub fn check(&self, input: Input<impl BufRead + Send>) -> io::Result<Report> {
        check_rows(input, self.terms()).map(|checked| checked.report)
    }

    fn terms(&self) -> Terms<'_> {
        Terms {
            contract: &self.contract,
            references: &self.references,
            options: self.options,
            wanted: None,
            profiler: None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Terms<'a> {
    pub contract: &'a Contract,
    pub references: &'a [KeySet],
    pub options: Options,
    pub wanted: Option<WantedKeys<'a>>,
    pub profiler: Option<&'a Fingerprinter>,
}

#[derive(Debug, Default)]
pub struct Checked {
    pub report: Report,
    pub keys: KeyTable,
    pub profile: Option<Profile>,
}

impl From<Report> for Checked {
    fn from(report: Report) -> Self {
        Self {
            report,
            ..Self::default()
        }
    }
}

impl From<Stop> for Report {
    fn from(stop: Stop) -> Self {
        Self {
            stop: Some(stop),
            ..Self::default()
        }
    }
}

pub fn check_rows(input: Input<impl BufRead + Send>, terms: Terms) -> io::Result<Checked> {
    let mut checked = match input {
        Input::Csv(input) => csv_file::check_csv(input, terms, BLOCK_BYTES)?,
        Input::Parquet(file) => parquet_file::check_parquet(file, terms)?,
        Input::Other(format) => Report::from(Stop::OtherFormat(format)).into(),
    };
    let Checked { report, .. } = &mut checked;
    let min_rows = terms.contract.file.min_rows;
    if report.stop.is_none() && report.rows < min_rows {
        report.missing_rows = Some(min_rows);
    }
    Ok(checked)
}

#[cfg(test)]
mod tests;
