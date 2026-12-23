use std::collections::BTreeMap;

use crate::csv::OpenQuote;
use crate::encoding::Encoding;
use crate::layout::HeaderProblem;

const MAX_KEPT_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    FieldCount,
    Quoting,
    Encoding,
    Required,
    Type,
    Decimals,
    Range,
    Length,
    Pattern,
    OneOf,
}

impl Rule {
    pub fn name(self) -> &'static str {
        match self {
            Self::FieldCount => "field-count",
            Self::Quoting => "quoting",
            Self::Encoding => "encoding",
            Self::Required => "required",
            Self::Type => "type",
            Self::Decimals => "decimals",
            Self::Range => "range",
            Self::Length => "length",
            Self::Pattern => "pattern",
            Self::OneOf => "one-of",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    Rows,
    Column { name: String, position: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    pub line: u64,
    pub value: Option<String>,
    pub note: Option<String>,
}

impl Sample {
    pub(crate) fn of(line: u64, value: &str, note: Option<String>) -> Self {
        Self {
            line,
            value: Some(value.chars().take(MAX_KEPT_CHARS).collect()),
            note,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub subject: Subject,
    pub rule: Rule,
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
    #[error("the header has none of the columns in the contract")]
    NoKnownColumn,
    #[error("the quote opened at {0} is never closed")]
    UnclosedQuote(OpenQuote),
    #[error("the row starting at line {line} is too long to be a row{}", quote_hint(.open_quote))]
    RowTooLong {
        line: u64,
        open_quote: Option<OpenQuote>,
    },
}

fn quote_hint(quote: &Option<OpenQuote>) -> String {
    match quote {
        Some(quote) => format!(", look for a missing quote after {quote}"),
        None => String::new(),
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub rows: u64,
    pub blank_lines: u64,
    pub missing_rows: Option<u64>,
    pub header: Vec<HeaderProblem>,
    pub findings: Vec<Finding>,
    pub stop: Option<Stop>,
}

impl Report {
    pub fn passed(&self) -> bool {
        self.problems() == 0
    }

    pub fn problems(&self) -> u64 {
        let rows: u64 = self.findings.iter().map(|finding| finding.count).sum();
        rows + self.header.len() as u64
            + u64::from(self.missing_rows.is_some())
            + u64::from(self.stop.is_some())
    }
}

#[derive(Debug, Default)]
struct Tally {
    count: u64,
    samples: Vec<Sample>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Place {
    Rows,
    Field(usize),
}

#[derive(Debug)]
pub struct Recorder {
    keep: usize,
    tallies: BTreeMap<(Place, Rule), Tally>,
}

impl Recorder {
    pub fn new(keep: usize) -> Self {
        Self {
            keep,
            tallies: BTreeMap::new(),
        }
    }

    pub fn add(&mut self, place: Place, rule: Rule, sample: impl FnOnce() -> Sample) {
        let tally = self.tallies.entry((place, rule)).or_default();
        tally.count += 1;
        if tally.samples.len() < self.keep {
            tally.samples.push(sample());
        }
    }

    pub fn into_findings(
        self,
        mut describe: impl FnMut(Place, Rule) -> (Subject, String),
    ) -> Vec<Finding> {
        self.tallies
            .into_iter()
            .map(|((place, rule), tally)| {
                let (subject, expectation) = describe(place, rule);
                Finding {
                    subject,
                    rule,
                    expectation,
                    count: tally.count,
                    samples: tally.samples,
                }
            })
            .collect()
    }
}
