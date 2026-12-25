mod csv_file;
mod parquet_file;
mod rows;

use std::io::{self, BufRead};

use crate::contract::{Contract, Reference, Severity};
use crate::input::Input;
use crate::keys::KeySet;
use crate::report::Report;
use crate::row::Row;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub samples: usize,
    pub strict: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            samples: 5,
            strict: false,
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

    pub fn check(&self, input: Input<impl BufRead>) -> io::Result<Report> {
        let terms = Terms {
            contract: &self.contract,
            references: &self.references,
            options: self.options,
        };
        check_rows(input, terms, |_| {})
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Terms<'a> {
    pub contract: &'a Contract,
    pub references: &'a [KeySet],
    pub options: Options,
}

pub fn check_rows(
    input: Input<impl BufRead>,
    terms: Terms,
    visit: impl FnMut(&Row),
) -> io::Result<Report> {
    let mut report = Report::default();
    match input {
        Input::Csv(input) => csv_file::check_csv(input, terms, visit, &mut report)?,
        Input::Parquet(file) => parquet_file::check_parquet(file, terms, visit, &mut report)?,
    }
    let min_rows = terms.contract.file.min_rows;
    if report.stop.is_none() && report.rows < min_rows {
        report.missing_rows = Some(min_rows);
    }
    Ok(report)
}
