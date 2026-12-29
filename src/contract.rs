mod across;
mod source;

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};

use regex::Regex;
use serde::Deserialize;

use crate::condition::Condition;
use crate::date::{DatePattern, Moment, PatternError};
use crate::encoding::Encoding;
use crate::layout::look_alike;
use crate::number::{Decimal, NumberFormat};
use crate::row::ValueType;
use crate::syntax::ExpressionError;
use source::{Located, RawContract};

#[derive(Debug, thiserror::Error)]
pub enum ContractError {
    #[error("{}", .0.to_string().trim_end())]
    Syntax(#[from] toml::de::Error),
    #[error("line {line}: {problem}")]
    Invalid {
        line: usize,
        problem: ContractProblem,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ContractProblem {
    #[error("the contract has no [[column]] table")]
    NoColumns,
    #[error("column `{0}` is declared twice")]
    DuplicateColumn(String),
    #[error("`delimiter` must be one ASCII character that is not a letter, a digit or a quote")]
    Delimiter,
    #[error("`{0}` must be one character that is not a letter, a digit or a sign")]
    Separator(&'static str),
    #[error("decimal and thousands separators are both `{0}`")]
    SameSeparator(char),
    #[error("column `{column}`: `{option}` does not apply to type {kind}")]
    NotApplicable {
        column: String,
        option: &'static str,
        kind: TypeName,
    },
    #[error("column `{column}`: `{option}` must be {expected}")]
    Bound {
        column: String,
        option: &'static str,
        expected: &'static str,
    },
    #[error("column `{column}`: `{min}` is greater than `{max}`")]
    EmptyRange {
        column: String,
        min: &'static str,
        max: &'static str,
    },
    #[error("column `{column}`: `format` is required for type {kind}, such as \"{example}\"")]
    MissingFormat {
        column: String,
        kind: TypeName,
        example: &'static str,
    },
    #[error("column `{column}`: {problem}")]
    Format {
        column: String,
        problem: PatternError,
    },
    #[error("column `{column}`: {problem}")]
    Pattern { column: String, problem: String },
    #[error("column `{0}`: `one_of` is empty")]
    NothingAllowed(String),
    #[error(transparent)]
    UnknownColumn(#[from] UnknownColumn),
    #[error("column `{0}` is listed twice")]
    RepeatedColumn(String),
    #[error("`{0}` is empty")]
    Blank(&'static str),
    #[error("`{option}` must be a percentage{}", up_to(.most))]
    Percentage {
        option: &'static str,
        most: Option<u32>,
    },
    #[error("`columns` and `key` must list the same number of columns")]
    KeyLength,
    #[error("`{option}`: {error}")]
    Expression {
        option: &'static str,
        error: ExpressionError,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("there is no column `{name}`{}", suggestion(.lookalike))]
pub struct UnknownColumn {
    pub name: String,
    pub lookalike: Option<String>,
}

fn up_to(most: &Option<u32>) -> String {
    match most {
        Some(most) => format!(" from 0 to {most}"),
        None => ", 0 or more".to_owned(),
    }
}

fn suggestion(lookalike: &Option<String>) -> String {
    match lookalike {
        Some(name) => format!(", did you mean `{name}`?"),
        None => String::new(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TypeName {
    Text,
    Integer,
    Decimal,
    Date,
    Datetime,
}

impl fmt::Display for TypeName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Text => "text",
            Self::Integer => "integer",
            Self::Decimal => "decimal",
            Self::Date => "date",
            Self::Datetime => "datetime",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColumnOrder {
    #[default]
    Fixed,
    Free,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExtraColumns {
    #[default]
    Reject,
    Allow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    #[default]
    Error,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SameRows {
    #[default]
    Reject,
    Allow,
}

#[derive(Debug, Clone)]
pub struct Contract {
    pub(crate) file: FileRules,
    pub(crate) compare: CompareRules,
    pub(crate) columns: Vec<Column>,
    pub(crate) uniques: Vec<Unique>,
    pub(crate) references: Vec<Reference>,
    pub(crate) rules: Vec<RowRule>,
}

#[derive(Debug, Clone)]
pub(crate) struct FileRules {
    pub delimiter: u8,
    pub encoding: Encoding,
    pub numbers: NumberFormat,
    pub null_values: Vec<String>,
    pub column_order: ColumnOrder,
    pub extra_columns: ExtraColumns,
    pub min_rows: u64,
    pub final_newline: bool,
}

impl FileRules {
    pub fn is_empty(&self, text: &str) -> bool {
        let trimmed = text.trim();
        trimmed.is_empty() || self.null_values.iter().any(|null| null == trimmed)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CompareRules {
    pub rows: f64,
    pub empty: f64,
    pub shift: f64,
    pub value: f64,
    pub same_rows: SameRows,
}

#[derive(Debug, Clone)]
pub(crate) struct Column {
    pub name: String,
    pub required: bool,
    pub is_compared: bool,
    pub severity: Severity,
    pub type_name: TypeName,
    pub kind: Kind,
}

impl Column {
    fn type_only(&self) -> Self {
        let kind = match &self.kind {
            Kind::Text(_) => Kind::Text(TextRules {
                length: Bounds::NONE,
                pattern: None,
                one_of: None,
            }),
            Kind::Integer(_) => Kind::Integer(Bounds::NONE),
            Kind::Decimal { .. } => Kind::Decimal {
                bounds: Bounds::NONE,
                max_decimals: None,
            },
            Kind::Date { pattern, .. } => Kind::Date {
                pattern: pattern.clone(),
                bounds: Bounds::NONE,
            },
        };
        Self {
            required: false,
            kind,
            ..self.clone()
        }
    }

    pub fn value_type(&self) -> ValueType {
        match self.type_name {
            TypeName::Text => ValueType::Text,
            TypeName::Integer | TypeName::Decimal => ValueType::Number,
            TypeName::Date => ValueType::Date,
            TypeName::Datetime => ValueType::Datetime,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Unique {
    pub columns: Vec<usize>,
    pub severity: Severity,
}

#[derive(Debug, Clone)]
pub struct Reference {
    pub(crate) name: String,
    pub(crate) contract: PathBuf,
    pub(crate) file: Option<PathBuf>,
    pub(crate) columns: Vec<usize>,
    pub(crate) key: Vec<KeyPart>,
    pub(crate) severity: Severity,
}

#[derive(Debug, Clone)]
pub(crate) struct KeyPart {
    pub name: String,
    pub value_type: ValueType,
}

impl Reference {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn contract(&self) -> &Path {
        &self.contract
    }

    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }
}

#[derive(Debug, Clone)]
pub(crate) struct RowRule {
    pub check: Condition,
    pub when: Option<Condition>,
    pub message: Option<String>,
    pub columns: Vec<usize>,
    pub severity: Severity,
}

#[derive(Debug, Clone)]
pub(crate) enum Kind {
    Text(TextRules),
    Integer(Bounds<Decimal>),
    Decimal {
        bounds: Bounds<Decimal>,
        max_decimals: Option<u32>,
    },
    Date {
        pattern: DatePattern,
        bounds: Bounds<Moment>,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct TextRules {
    pub length: Bounds<usize>,
    pub pattern: Option<Pattern>,
    pub one_of: Option<Choices>,
}

#[derive(Debug, Clone)]
pub(crate) struct Choices {
    pub values: BTreeSet<String>,
    pub shown: String,
}

#[derive(Debug, Clone)]
pub(crate) struct Pattern {
    pub source: String,
    pub regex: Regex,
}

#[derive(Debug, Clone)]
pub(crate) struct Bounds<T> {
    pub min: Option<Bound<T>>,
    pub max: Option<Bound<T>>,
}

#[derive(Debug, Clone)]
pub(crate) struct Bound<T> {
    pub value: T,
    pub shown: String,
}

impl<T> Bounds<T> {
    const NONE: Self = Self {
        min: None,
        max: None,
    };
}

impl<T: Ord> Bounds<T> {
    pub fn contains(&self, value: &T) -> bool {
        self.min.as_ref().is_none_or(|min| *value >= min.value)
            && self.max.as_ref().is_none_or(|max| *value <= max.value)
    }

    fn is_empty(&self) -> bool {
        match (&self.min, &self.max) {
            (Some(min), Some(max)) => min.value > max.value,
            _ => false,
        }
    }
}

impl<T> fmt::Display for Bounds<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.min, &self.max) {
            (Some(min), Some(max)) => write!(formatter, "{} to {}", min.shown, max.shown),
            (Some(min), None) => write!(formatter, "at least {}", min.shown),
            (None, Some(max)) => write!(formatter, "at most {}", max.shown),
            (None, None) => formatter.write_str("anything"),
        }
    }
}

impl Contract {
    pub fn parse(source: &str) -> Result<Self, ContractError> {
        let raw: RawContract = toml::from_str(source)?;
        raw.build()
            .map_err(|Located { at, problem }| ContractError::Invalid {
                line: source[..at].matches('\n').count() + 1,
                problem,
            })
    }

    pub fn references(&self) -> &[Reference] {
        &self.references
    }

    pub(crate) fn types_only(&self) -> Self {
        Self {
            columns: self.columns.iter().map(Column::type_only).collect(),
            uniques: Vec::new(),
            references: Vec::new(),
            rules: Vec::new(),
            ..self.clone()
        }
    }
}

pub(crate) fn find_column(columns: &[Column], name: &str) -> Result<usize, UnknownColumn> {
    columns
        .iter()
        .position(|column| column.name == name)
        .ok_or_else(|| UnknownColumn {
            name: name.to_owned(),
            lookalike: columns
                .iter()
                .find(|column| look_alike(name, &column.name))
                .map(|column| column.name.clone()),
        })
}

#[cfg(test)]
mod tests;
