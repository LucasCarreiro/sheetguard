use std::ops::Range as ByteRange;

use regex::Regex;
use serde::Deserialize;
use toml::Spanned;
use toml::value::{Datetime, Value};

use super::across::{RawReference, RawRule, RawUnique};
use super::{
    Bound, Bounds, Choices, Column, ColumnOrder, CompareRules, Contract, ContractProblem,
    ExtraColumns, FileRules, Kind, Pattern, SameRows, Severity, TextRules, TypeName, Unique,
};
use crate::date::{DatePattern, Moment, PatternError};
use crate::encoding::Encoding;
use crate::number::{Decimal, NumberFormat};
use crate::wording::grouped;

const MAX_FLOAT_DIGITS: usize = 15;
const MAX_LISTED_CHOICES: usize = 20;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawContract {
    #[serde(default)]
    file: RawFile,
    #[serde(default)]
    compare: RawCompare,
    #[serde(default, rename = "column")]
    columns: Vec<RawColumn>,
    #[serde(default, rename = "unique")]
    uniques: Vec<RawUnique>,
    #[serde(default, rename = "reference")]
    references: Vec<RawReference>,
    #[serde(default, rename = "rule")]
    rules: Vec<RawRule>,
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
    final_newline: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct RawCompare {
    rows: Option<Spanned<f64>>,
    empty: Option<Spanned<f64>>,
    shift: Option<Spanned<f64>>,
    value: Option<Spanned<f64>>,
    same_rows: SameRows,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawColumn {
    name: Spanned<String>,
    #[serde(rename = "type")]
    kind: TypeName,
    #[serde(default = "yes")]
    required: bool,
    #[serde(default = "yes")]
    compare: bool,
    #[serde(default)]
    unique: bool,
    #[serde(default)]
    severity: Severity,
    min: Option<Spanned<Value>>,
    max: Option<Spanned<Value>>,
    max_decimals: Option<Spanned<u32>>,
    format: Option<Spanned<String>>,
    min_length: Option<Spanned<usize>>,
    max_length: Option<Spanned<usize>>,
    pattern: Option<Spanned<String>>,
    one_of: Option<Spanned<Vec<String>>>,
}

fn yes() -> bool {
    true
}

fn span_of<T>(option: &Option<Spanned<T>>) -> Option<ByteRange<usize>> {
    option.as_ref().map(Spanned::span)
}

pub struct Located {
    pub at: usize,
    pub problem: ContractProblem,
}

pub fn located(span: ByteRange<usize>, problem: ContractProblem) -> Located {
    Located {
        at: span.start,
        problem,
    }
}

impl RawContract {
    pub fn build(self) -> Result<Contract, Located> {
        if self.columns.is_empty() {
            return Err(located(0..0, ContractProblem::NoColumns));
        }
        let file = self.file.build()?;
        let compare = self.compare.build()?;
        let mut columns: Vec<Column> = Vec::with_capacity(self.columns.len());
        let mut uniques = Vec::new();
        for raw in self.columns {
            let name = raw.name.get_ref();
            if columns.iter().any(|column| column.name == *name) {
                return Err(located(
                    raw.name.span(),
                    ContractProblem::DuplicateColumn(name.clone()),
                ));
            }
            if raw.unique {
                uniques.push(Unique {
                    columns: vec![columns.len()],
                    severity: raw.severity,
                });
            }
            columns.push(raw.build()?);
        }
        for raw in self.uniques {
            uniques.push(raw.build(&columns)?);
        }
        let references = self
            .references
            .into_iter()
            .map(|raw| raw.build(&columns))
            .collect::<Result<_, _>>()?;
        let rules = self
            .rules
            .into_iter()
            .map(|raw| raw.build(&columns))
            .collect::<Result<_, _>>()?;
        Ok(Contract {
            file,
            compare,
            columns,
            uniques,
            references,
            rules,
        })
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
            final_newline: self.final_newline,
        })
    }
}

impl RawCompare {
    fn build(self) -> Result<CompareRules, Located> {
        Ok(CompareRules {
            rows: read_percentage("rows", self.rows, 30.0, None)?,
            empty: read_percentage("empty", self.empty, 5.0, Some(100))?,
            shift: read_percentage("shift", self.shift, 10.0, Some(100))?,
            value: read_percentage("value", self.value, 1.0, Some(100))?,
            same_rows: self.same_rows,
        })
    }
}

fn read_percentage(
    option: &'static str,
    given: Option<Spanned<f64>>,
    default: f64,
    most: Option<u32>,
) -> Result<f64, Located> {
    let Some(given) = given else {
        return Ok(default / 100.0);
    };
    let percentage = *given.get_ref();
    let highest = most.map_or(f64::MAX, f64::from);
    if (0.0..=highest).contains(&percentage) {
        Ok(percentage / 100.0)
    } else {
        let problem = ContractProblem::Percentage { option, most };
        Err(located(given.span(), problem))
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
            is_compared: self.compare,
            severity: self.severity,
            type_name: self.kind,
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
            one_of: self.one_of.as_ref().map(|allowed| Choices {
                values: allowed.get_ref().iter().cloned().collect(),
                shown: list_choices(allowed.get_ref()),
            }),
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

fn list_choices(allowed: &[String]) -> String {
    let (listed, hidden) = allowed.split_at(allowed.len().min(MAX_LISTED_CHOICES));
    let listed = listed.join(", ");
    match hidden.len() {
        0 => listed,
        hidden => format!("{listed} and {} more", grouped(hidden as u64)),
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
        moment.nanosecond = time.nanosecond.unwrap_or(0);
    }
    Some(moment)
}
