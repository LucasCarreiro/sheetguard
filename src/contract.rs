use std::fmt;
use std::ops::Range as ByteRange;

use regex::Regex;
use serde::Deserialize;
use toml::Spanned;
use toml::value::{Datetime, Value};

use crate::date::{DatePattern, Moment, PatternError};
use crate::encoding::Encoding;
use crate::number::{Decimal, NumberFormat};

const MAX_FLOAT_DIGITS: usize = 15;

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

#[derive(Debug, Clone)]
pub struct Contract {
    pub(crate) file: FileRules,
    pub(crate) columns: Vec<Column>,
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
}

#[derive(Debug, Clone)]
pub(crate) struct Column {
    pub name: String,
    pub required: bool,
    pub kind: Kind,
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
    pub one_of: Option<Vec<String>>,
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

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawContract {
    #[serde(default)]
    file: RawFile,
    #[serde(default, rename = "column")]
    columns: Vec<RawColumn>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct RawFile {
    delimiter: Option<Spanned<String>>,
    encoding: Encoding,
    decimal_separator: Option<Spanned<String>>,
    thousands_separator: Option<Spanned<String>>,
    null_values: Vec<String>,
    column_order: ColumnOrder,
    extra_columns: ExtraColumns,
    min_rows: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawColumn {
    name: Spanned<String>,
    #[serde(rename = "type")]
    kind: TypeName,
    #[serde(default = "required_by_default")]
    required: bool,
    min: Option<Spanned<Value>>,
    max: Option<Spanned<Value>>,
    max_decimals: Option<Spanned<u32>>,
    format: Option<Spanned<String>>,
    min_length: Option<Spanned<usize>>,
    max_length: Option<Spanned<usize>>,
    pattern: Option<Spanned<String>>,
    one_of: Option<Spanned<Vec<String>>>,
}

fn required_by_default() -> bool {
    true
}

fn span_of<T>(option: &Option<Spanned<T>>) -> Option<ByteRange<usize>> {
    option.as_ref().map(Spanned::span)
}

struct Located {
    at: usize,
    problem: ContractProblem,
}

fn located(span: ByteRange<usize>, problem: ContractProblem) -> Located {
    Located {
        at: span.start,
        problem,
    }
}

impl Contract {
    pub fn parse(source: &str) -> Result<Self, ContractError> {
        let raw: RawContract = toml::from_str(source)?;
        Self::from_raw(raw).map_err(|Located { at, problem }| ContractError::Invalid {
            line: source[..at].matches('\n').count() + 1,
            problem,
        })
    }

    fn from_raw(raw: RawContract) -> Result<Self, Located> {
        if raw.columns.is_empty() {
            return Err(located(0..0, ContractProblem::NoColumns));
        }
        let file = raw.file.build()?;
        let mut columns: Vec<Column> = Vec::with_capacity(raw.columns.len());
        for raw in raw.columns {
            if columns
                .iter()
                .any(|column| column.name == *raw.name.get_ref())
            {
                let name = raw.name.get_ref().clone();
                return Err(located(
                    raw.name.span(),
                    ContractProblem::DuplicateColumn(name),
                ));
            }
            columns.push(raw.build()?);
        }
        Ok(Self { file, columns })
    }
}

impl RawFile {
    fn build(self) -> Result<FileRules, Located> {
        let delimiter = match &self.delimiter {
            None => b',',
            Some(text) => match text.get_ref().as_bytes() {
                &[byte] if is_delimiter(byte) => byte,
                _ => return Err(located(text.span(), ContractProblem::Delimiter)),
            },
        };
        let decimal = read_separator("decimal_separator", self.decimal_separator.as_ref())?;
        let thousands = read_separator("thousands_separator", self.thousands_separator.as_ref())?;
        let numbers = NumberFormat {
            decimal: decimal.unwrap_or(NumberFormat::PLAIN.decimal),
            thousands,
        };
        if let Some(thousands) = &self.thousands_separator
            && numbers.thousands == Some(numbers.decimal)
        {
            return Err(located(
                thousands.span(),
                ContractProblem::SameSeparator(numbers.decimal),
            ));
        }
        Ok(FileRules {
            delimiter,
            encoding: self.encoding,
            numbers,
            null_values: self.null_values,
            column_order: self.column_order,
            extra_columns: self.extra_columns,
            min_rows: self.min_rows.unwrap_or(1),
        })
    }
}

fn is_delimiter(byte: u8) -> bool {
    byte.is_ascii() && !byte.is_ascii_alphanumeric() && !matches!(byte, b'"' | b'\r' | b'\n')
}

fn read_separator(
    option: &'static str,
    text: Option<&Spanned<String>>,
) -> Result<Option<char>, Located> {
    let Some(text) = text else {
        return Ok(None);
    };
    let mut chars = text.get_ref().chars();
    match (chars.next(), chars.next()) {
        (Some(only), None) if !only.is_alphanumeric() && !matches!(only, '-' | '+' | '"') => {
            Ok(Some(only))
        }
        _ => Err(located(text.span(), ContractProblem::Separator(option))),
    }
}

impl RawColumn {
    fn build(self) -> Result<Column, Located> {
        self.reject_options_of_other_types()?;
        let kind = match self.kind {
            TypeName::Text => Kind::Text(self.text_rules()?),
            TypeName::Integer => {
                Kind::Integer(self.bounds("a whole number", |value| match value {
                    Value::Integer(number) => Some(Decimal::from(*number)),
                    Value::String(text) => NumberFormat::PLAIN.parse_integer(text).ok(),
                    _ => None,
                })?)
            }
            TypeName::Decimal => Kind::Decimal {
                bounds: self.bounds(
                    "a number, quoted when it has more than 15 digits",
                    read_decimal_bound,
                )?,
                max_decimals: self.max_decimals.as_ref().map(|limit| *limit.get_ref()),
            },
            TypeName::Date => Kind::Date {
                pattern: self.date_pattern("DD/MM/YYYY", DatePattern::date)?,
                bounds: self.bounds("a date such as 2026-01-31, without quotes", |value| {
                    match value {
                        Value::Datetime(datetime) if datetime.time.is_none() => {
                            read_moment(datetime)
                        }
                        _ => None,
                    }
                })?,
            },
            TypeName::Datetime => Kind::Date {
                pattern: self.date_pattern("YYYY-MM-DD hh:mm:ss", DatePattern::datetime)?,
                bounds: self.bounds(
                    "a local date and time such as 2026-01-31T23:59:59, without quotes",
                    |value| match value {
                        Value::Datetime(datetime)
                            if datetime.time.is_some() && datetime.offset.is_none() =>
                        {
                            read_moment(datetime)
                        }
                        _ => None,
                    },
                )?,
            },
        };
        Ok(Column {
            name: self.name.into_inner(),
            required: self.required,
            kind,
        })
    }

    fn name(&self) -> String {
        self.name.get_ref().clone()
    }

    fn reject_options_of_other_types(&self) -> Result<(), Located> {
        use TypeName::{Date, Datetime, Decimal, Integer, Text};
        let ordered = [Integer, Decimal, Date, Datetime].as_slice();
        let options = [
            ("min", span_of(&self.min), ordered),
            ("max", span_of(&self.max), ordered),
            ("max_decimals", span_of(&self.max_decimals), &[Decimal]),
            ("format", span_of(&self.format), &[Date, Datetime]),
            ("min_length", span_of(&self.min_length), &[Text]),
            ("max_length", span_of(&self.max_length), &[Text]),
            ("pattern", span_of(&self.pattern), &[Text]),
            ("one_of", span_of(&self.one_of), &[Text]),
        ];
        for (option, span, kinds) in options {
            if let Some(span) = span
                && !kinds.contains(&self.kind)
            {
                return Err(located(
                    span,
                    ContractProblem::NotApplicable {
                        column: self.name(),
                        option,
                        kind: self.kind,
                    },
                ));
            }
        }
        Ok(())
    }

    fn text_rules(&self) -> Result<TextRules, Located> {
        let length_bound = |limit: &Option<Spanned<usize>>| {
            limit.as_ref().map(|limit| Bound {
                value: *limit.get_ref(),
                shown: limit.get_ref().to_string(),
            })
        };
        let length = Bounds {
            min: length_bound(&self.min_length),
            max: length_bound(&self.max_length),
        };
        self.reject_empty_range(
            &length,
            ("min_length", "max_length"),
            span_of(&self.min_length),
        )?;
        let pattern = match &self.pattern {
            None => None,
            Some(source) => Some(self.compile_pattern(source)?),
        };
        if let Some(allowed) = &self.one_of
            && allowed.get_ref().is_empty()
        {
            return Err(located(
                allowed.span(),
                ContractProblem::NothingAllowed(self.name()),
            ));
        }
        Ok(TextRules {
            length,
            pattern,
            one_of: self
                .one_of
                .as_ref()
                .map(|allowed| allowed.get_ref().clone()),
        })
    }

    fn compile_pattern(&self, source: &Spanned<String>) -> Result<Pattern, Located> {
        let pattern_error = |error: regex::Error| {
            located(
                source.span(),
                ContractProblem::Pattern {
                    column: self.name(),
                    problem: error.to_string(),
                },
            )
        };
        Regex::new(source.get_ref()).map_err(pattern_error)?;
        let regex = Regex::new(&format!(r"\A(?:{})\z", source.get_ref())).map_err(pattern_error)?;
        Ok(Pattern {
            source: source.get_ref().clone(),
            regex,
        })
    }

    fn date_pattern(
        &self,
        example: &'static str,
        read: fn(&str) -> Result<DatePattern, PatternError>,
    ) -> Result<DatePattern, Located> {
        let Some(format) = &self.format else {
            return Err(located(
                self.name.span(),
                ContractProblem::MissingFormat {
                    column: self.name(),
                    kind: self.kind,
                    example,
                },
            ));
        };
        read(format.get_ref()).map_err(|problem| {
            located(
                format.span(),
                ContractProblem::Format {
                    column: self.name(),
                    problem,
                },
            )
        })
    }

    fn bounds<T: Ord>(
        &self,
        expected: &'static str,
        read: fn(&Value) -> Option<T>,
    ) -> Result<Bounds<T>, Located> {
        let bound = |option: &'static str, raw: &Option<Spanned<Value>>| {
            let Some(raw) = raw else {
                return Ok(None);
            };
            let Some(value) = read(raw.get_ref()) else {
                return Err(located(
                    raw.span(),
                    ContractProblem::Bound {
                        column: self.name(),
                        option,
                        expected,
                    },
                ));
            };
            let shown = match raw.get_ref() {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            Ok(Some(Bound { value, shown }))
        };
        let bounds = Bounds {
            min: bound("min", &self.min)?,
            max: bound("max", &self.max)?,
        };
        self.reject_empty_range(&bounds, ("min", "max"), span_of(&self.min))?;
        Ok(bounds)
    }

    fn reject_empty_range<T: Ord>(
        &self,
        bounds: &Bounds<T>,
        (min, max): (&'static str, &'static str),
        span: Option<ByteRange<usize>>,
    ) -> Result<(), Located> {
        match span {
            Some(span) if bounds.is_empty() => Err(located(
                span,
                ContractProblem::EmptyRange {
                    column: self.name(),
                    min,
                    max,
                },
            )),
            _ => Ok(()),
        }
    }
}

fn read_decimal_bound(value: &Value) -> Option<Decimal> {
    match value {
        Value::Integer(number) => Some(Decimal::from(*number)),
        Value::String(text) => NumberFormat::PLAIN.parse(text).ok(),
        Value::Float(number) => {
            let shortest = number.to_string();
            let digits = shortest
                .trim_start_matches(['-', '0', '.'])
                .bytes()
                .filter(u8::is_ascii_digit)
                .count();
            (digits <= MAX_FLOAT_DIGITS)
                .then(|| NumberFormat::PLAIN.parse(&shortest).ok())
                .flatten()
        }
        _ => None,
    }
}

fn read_moment(datetime: &Datetime) -> Option<Moment> {
    let date = datetime.date?;
    let mut moment = Moment {
        year: date.year,
        month: date.month,
        day: date.day,
        ..Moment::default()
    };
    if let Some(time) = datetime.time {
        moment.hour = time.hour;
        moment.minute = time.minute;
        moment.second = time.second.unwrap_or(0);
    }
    Some(moment)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(options: &str) -> Result<Column, String> {
        let source = format!("[[column]]\nname = \"c\"\n{options}\n");
        Contract::parse(&source)
            .map(|mut contract| contract.columns.remove(0))
            .map_err(|error| error.to_string())
    }

    fn problem(source: &str) -> String {
        Contract::parse(source).unwrap_err().to_string()
    }

    #[test]
    fn is_strict_unless_told_otherwise() {
        let contract = Contract::parse("[[column]]\nname = \"id\"\ntype = \"integer\"\n").unwrap();
        assert!(contract.columns[0].required);
        assert_eq!(contract.file.delimiter, b',');
        assert_eq!(contract.file.encoding, Encoding::Utf8);
        assert_eq!(contract.file.numbers, NumberFormat::PLAIN);
        assert_eq!(contract.file.column_order, ColumnOrder::Fixed);
        assert_eq!(contract.file.extra_columns, ExtraColumns::Reject);
        assert_eq!(contract.file.min_rows, 1);
    }

    #[test]
    fn points_at_the_line_of_a_mistake() {
        let source = "[file]\ndelimiter = \";\"\n\n[[column]]\nname = \"sku\"\ntype = \"text\"\nmax_decimals = 2\n";
        assert_eq!(
            problem(source),
            "line 7: column `sku`: `max_decimals` does not apply to type text"
        );
        let source = "[[column]]\nname = \"a\"\ntype = \"text\"\n\n[[column]]\nname = \"a\"\ntype = \"text\"\n";
        assert_eq!(problem(source), "line 6: column `a` is declared twice");
    }

    #[test]
    fn names_misspelled_options() {
        let error = column("type = \"text\"\nreqired = false").unwrap_err();
        assert!(error.contains("line 4"), "{error}");
        assert!(error.contains("unknown field `reqired`"), "{error}");
    }

    #[test]
    fn refuses_a_contract_without_columns() {
        assert_eq!(
            problem("[file]\ndelimiter = \";\"\n"),
            "line 1: the contract has no [[column]] table"
        );
    }

    #[test]
    fn refuses_separators_that_make_numbers_ambiguous() {
        let columns = "[[column]]\nname = \"c\"\ntype = \"text\"\n";
        for (file, expected) in [
            (
                "thousands_separator = \".\"",
                "line 2: decimal and thousands separators are both `.`",
            ),
            (
                "decimal_separator = \"ab\"",
                "line 2: `decimal_separator` must be one character that is not a letter, a digit or a sign",
            ),
            (
                "delimiter = \"\"",
                "line 2: `delimiter` must be one ASCII character that is not a letter, a digit or a quote",
            ),
        ] {
            assert_eq!(problem(&format!("[file]\n{file}\n{columns}")), expected);
        }
    }

    #[test]
    fn keeps_decimal_bounds_exact() {
        let Kind::Decimal { bounds, .. } =
            column("type = \"decimal\"\nmin = 0.1\nmax = \"12345678901234567890.01\"")
                .unwrap()
                .kind
        else {
            panic!("not a decimal column");
        };
        let read = |text| NumberFormat::PLAIN.parse(text).unwrap();
        assert!(bounds.contains(&read("0.1")));
        assert!(!bounds.contains(&read("0.09999999999999999999")));
        assert!(bounds.contains(&read("12345678901234567890.01")));
        assert!(!bounds.contains(&read("12345678901234567890.02")));
        assert_eq!(bounds.to_string(), "0.1 to 12345678901234567890.01");
    }

    #[test]
    fn refuses_bounds_of_the_wrong_kind() {
        for (options, expected) in [
            (
                "type = \"decimal\"\nmin = 1234567890.1234567",
                "line 4: column `c`: `min` must be a number, quoted when it has more than 15 digits",
            ),
            (
                "type = \"integer\"\nmax = 1.5",
                "line 4: column `c`: `max` must be a whole number",
            ),
            (
                "type = \"date\"\nformat = \"YYYY-MM-DD\"\nmin = \"2026-01-01\"",
                "line 5: column `c`: `min` must be a date such as 2026-01-31, without quotes",
            ),
            (
                "type = \"datetime\"\nformat = \"YYYY-MM-DD hh:mm\"\nmax = 2026-12-31",
                "line 5: column `c`: `max` must be a local date and time such as 2026-01-31T23:59:59, without quotes",
            ),
            (
                "type = \"integer\"\nmin = 10\nmax = 9",
                "line 4: column `c`: `min` is greater than `max`",
            ),
            (
                "type = \"text\"\nmin_length = 3\nmax_length = 2",
                "line 4: column `c`: `min_length` is greater than `max_length`",
            ),
        ] {
            assert_eq!(column(options).unwrap_err(), expected);
        }
    }

    #[test]
    fn explains_date_formats() {
        assert_eq!(
            column("type = \"date\"").unwrap_err(),
            "line 2: column `c`: `format` is required for type date, such as \"DD/MM/YYYY\""
        );
        assert_eq!(
            column("type = \"date\"\nformat = \"DD/MM/YY\"").unwrap_err(),
            "line 4: column `c`: `YY` is not a date part; use YYYY, MM, DD, hh, mm and ss"
        );
    }

    #[test]
    fn matches_patterns_against_the_whole_cell() {
        let Kind::Text(rules) = column("type = \"text\"\npattern = \"A|BC\"").unwrap().kind else {
            panic!("not a text column");
        };
        let regex = rules.pattern.unwrap().regex;
        assert!(regex.is_match("BC"));
        assert!(!regex.is_match("ABC"));
        assert!(!regex.is_match("A\n"));
        assert!(
            column("type = \"text\"\npattern = \"(\"")
                .unwrap_err()
                .starts_with("line 4: column `c`: regex parse error")
        );
        assert!(column("type = \"text\"\npattern = \"a)(b\"").is_err());
        assert_eq!(
            column("type = \"text\"\none_of = []").unwrap_err(),
            "line 4: column `c`: `one_of` is empty"
        );
    }
}
