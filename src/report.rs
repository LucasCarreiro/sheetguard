use std::collections::BTreeMap;
use std::fmt;

use crate::contract::Severity;
use crate::csv::{Damage, LongRow, OpenQuote};
use crate::encoding::Encoding;
use crate::input::OtherFormat;
use crate::layout::ColumnProblem;
use crate::wording::{counted, grouped};

const MAX_KEPT_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    NullBytes,
    RepeatedHeader,
    FieldCount,
    FinalNewline,
    Quoting,
    Encoding,
    Required,
    Type,
    Decimals,
    Range,
    Length,
    Pattern,
    OneOf,
    Unique,
    Reference,
    Condition,
}

impl Rule {
    pub fn name(self) -> &'static str {
        match self {
            Self::NullBytes => "null-bytes",
            Self::RepeatedHeader => "repeated-header",
            Self::FieldCount => "field-count",
            Self::FinalNewline => "final-newline",
            Self::Quoting => "quoting",
            Self::Encoding => "encoding",
            Self::Required => "required",
            Self::Type => "type",
            Self::Decimals => "decimals",
            Self::Range => "range",
            Self::Length => "length",
            Self::Pattern => "pattern",
            Self::OneOf => "one-of",
            Self::Unique => "unique",
            Self::Reference => "reference",
            Self::Condition => "condition",
        }
    }
}

impl From<Damage> for Rule {
    fn from(damage: Damage) -> Self {
        match damage {
            Damage::NullBytes => Self::NullBytes,
            Damage::FieldCount => Self::FieldCount,
            Damage::RepeatedHeader => Self::RepeatedHeader,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    File,
    Column(usize),
    Unique(usize),
    Reference(usize),
    Rule(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    Rows,
    Column { name: String, position: usize },
    Columns(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Line,
    Row,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Location {
    pub unit: Unit,
    pub number: u64,
}

impl Location {
    pub(crate) fn line(number: u64) -> Self {
        Self {
            unit: Unit::Line,
            number,
        }
    }

    pub(crate) fn row(number: u64) -> Self {
        Self {
            unit: Unit::Row,
            number,
        }
    }
}

impl fmt::Display for Location {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let unit = match self.unit {
            Unit::Line => "line",
            Unit::Row => "row",
        };
        write!(formatter, "{unit} {}", self.number)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    pub location: Location,
    pub values: Vec<String>,
    pub note: Option<String>,
}

impl Sample {
    pub(crate) fn of(location: Location, value: &str, note: Option<String>) -> Self {
        Self::of_many(location, [value], note)
    }

    pub(crate) fn of_many<T: AsRef<str>>(
        location: Location,
        values: impl IntoIterator<Item = T>,
        note: Option<String>,
    ) -> Self {
        let shortened = |value: T| shortened(value.as_ref()).to_owned();
        Self {
            location,
            values: values.into_iter().map(shortened).collect(),
            note,
        }
    }
}

pub fn shortened(value: &str) -> &str {
    match value.char_indices().nth(MAX_KEPT_CHARS) {
        Some((end, _)) => &value[..end],
        None => value,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub check: Check,
    pub subject: Subject,
    pub rule: Rule,
    pub severity: Severity,
    pub expectation: String,
    pub count: u64,
    pub samples: Vec<Sample>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Stop {
    #[error("the file is empty")]
    Empty,
    #[error("the file is UTF-16, the contract says {0}")]
    Utf16(Encoding),
    #[error("the file starts with a UTF-8 byte order mark, the contract says {0}")]
    UnexpectedUtf8(Encoding),
    #[error("the header is split by {found:?}, the contract says {expected:?}")]
    OtherDelimiter { found: char, expected: char },
    #[error("the file has none of the columns in the contract")]
    NoKnownColumn,
    #[error(
        "the header has {} and the contract has {}, line breaks may be missing",
        counted(*.found as u64, "column", "columns"),
        grouped(*.expected as u64)
    )]
    TooManyColumns { found: usize, expected: usize },
    #[error("the file {0}")]
    OtherFormat(OtherFormat),
    #[error("the file starts like Parquet but cannot be read: {0}")]
    BrokenParquet(String),
    #[error("the quote opened at {0} is never closed")]
    UnclosedQuote(OpenQuote),
    #[error("the row starting at line {line} is too long to be a row{}", hint(.cause))]
    RowTooLong { line: u64, cause: Option<LongRow> },
}

impl Stop {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Empty => "empty-file",
            Self::Utf16(_) | Self::UnexpectedUtf8(_) => "file-encoding",
            Self::OtherDelimiter { .. } => "delimiter",
            Self::NoKnownColumn => "no-known-column",
            Self::TooManyColumns { .. } => "too-many-columns",
            Self::OtherFormat(_) => "other-format",
            Self::BrokenParquet(_) => "broken-parquet",
            Self::UnclosedQuote(_) => "unclosed-quote",
            Self::RowTooLong { .. } => "row-too-long",
        }
    }
}

fn hint(cause: &Option<LongRow>) -> String {
    match cause {
        Some(LongRow::OpenQuote(quote)) => format!(", look for a missing quote after {quote}"),
        Some(LongRow::NullBytes) => {
            " and has null bytes, as if it had never been written".to_owned()
        }
        None => String::new(),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub rows: u64,
    pub blank_lines: u64,
    pub missing_rows: Option<u64>,
    pub columns: Vec<ColumnProblem>,
    pub findings: Vec<Finding>,
    pub stop: Option<Stop>,
}

impl Report {
    pub fn passed(&self) -> bool {
        self.errors() == 0
    }

    pub fn errors(&self) -> u64 {
        self.count(Severity::Error)
            + self.columns.len() as u64
            + u64::from(self.missing_rows.is_some())
            + u64::from(self.stop.is_some())
    }

    pub fn warnings(&self) -> u64 {
        self.count(Severity::Warning)
    }

    fn count(&self, severity: Severity) -> u64 {
        self.findings
            .iter()
            .filter(|finding| finding.severity == severity)
            .map(|finding| finding.count)
            .sum()
    }
}

#[derive(Debug, Default)]
pub struct Tally {
    count: u64,
    samples: Vec<Sample>,
}

impl Tally {
    pub fn add(&mut self, keep: usize, number: u64, sample: impl FnOnce() -> Sample) {
        self.count += 1;
        let place = self
            .samples
            .partition_point(|sample| sample.location.number <= number);
        if place < keep {
            self.samples.insert(place, sample());
            self.samples.truncate(keep);
        }
    }

    pub fn append(&mut self, keep: usize, later: Self) {
        self.count += later.count;
        self.samples.extend(later.samples);
        self.samples.truncate(keep);
    }

    pub fn into_finding(
        self,
        check: Check,
        subject: Subject,
        rule: Rule,
        severity: Severity,
        expectation: String,
    ) -> Option<Finding> {
        (self.count > 0).then_some(Finding {
            check,
            subject,
            rule,
            severity,
            expectation,
            count: self.count,
            samples: self.samples,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    Rows,
    Field(usize),
}

pub type Tallies = BTreeMap<(Place, Rule), Tally>;
