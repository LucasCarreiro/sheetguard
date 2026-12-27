mod change;
mod html;
mod json;
mod junit;
mod markup;
mod outcome;
mod problem;
mod text;

use std::io::{self, Write};

use crate::compare::Drift;
use crate::contract::Contract;
use crate::report::Report;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Text,
    Json,
    Junit,
    Html,
}

#[derive(Debug)]
pub struct CheckedFile {
    pub name: String,
    pub outcome: Result<Report, String>,
}

#[derive(Debug, Clone, Copy)]
pub struct CheckRun<'a> {
    pub contract: &'a Contract,
    pub contract_name: &'a str,
    pub files: &'a [CheckedFile],
}

impl CheckRun<'_> {
    pub fn write(&self, format: Format, out: &mut dyn Write) -> io::Result<()> {
        match format {
            Format::Text => text::write_check(out, self),
            Format::Json => json::write_check(out, self),
            Format::Junit => junit::write_check(out, self),
            Format::Html => html::write_check(out, self),
        }
    }

    fn verdict(&self) -> Verdict {
        let verdicts = self.files.iter().map(CheckedFile::verdict);
        verdicts.max().unwrap_or(Verdict::Passed)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CompareRun<'a> {
    pub contract_name: &'a str,
    pub previous_name: &'a str,
    pub current_name: &'a str,
    pub outcome: Result<&'a Drift, &'a str>,
}

impl CompareRun<'_> {
    pub fn write(&self, format: Format, out: &mut dyn Write) -> io::Result<()> {
        match format {
            Format::Text => text::write_compare(out, self),
            Format::Json => json::write_compare(out, self),
            Format::Junit => junit::write_compare(out, self),
            Format::Html => html::write_compare(out, self),
        }
    }
}

impl CheckedFile {
    fn verdict(&self) -> Verdict {
        self.outcome
            .as_ref()
            .map_or(Verdict::NotChecked, Verdict::of)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Verdict {
    Passed,
    Warned,
    Failed,
    NotChecked,
}

impl Verdict {
    fn of(report: &Report) -> Self {
        match (report.errors(), report.warnings()) {
            (0, 0) => Self::Passed,
            (0, _) => Self::Warned,
            _ => Self::Failed,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Passed => "PASS",
            Self::Warned => "WARN",
            Self::Failed => "FAIL",
            Self::NotChecked => "NOT CHECKED",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Warned => "warned",
            Self::Failed => "failed",
            Self::NotChecked => "not-checked",
        }
    }
}
