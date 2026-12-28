use std::fmt;

use toml::Value;

use crate::date::Moment;
use crate::encoding::Encoding;
use crate::number::{Decimal, NumberFormat};
use crate::wording::{counted, grouped};

use super::evidence::{Decimals, NumberEvidence, TextEvidence};
use super::notation::OtherReading;
use crate::range::Range;

const MAX_BARE_DIGITS: u32 = 15;

#[derive(Debug)]
pub struct Draft {
    pub(super) rows: u64,
    pub(super) file: FileDraft,
    pub(super) columns: Vec<ColumnDraft>,
    pub(super) left_out: Vec<LeftOut>,
}

#[derive(Debug)]
pub(super) struct FileDraft {
    pub delimiter: u8,
    pub encoding: Encoding,
    pub numbers: NumberFormat,
    pub other_reading: Option<OtherReading>,
    pub null_values: Vec<&'static str>,
    pub final_newline: bool,
}

impl Default for FileDraft {
    fn default() -> Self {
        Self {
            delimiter: b',',
            encoding: Encoding::Utf8,
            numbers: NumberFormat::PLAIN,
            other_reading: None,
            null_values: Vec::new(),
            final_newline: false,
        }
    }
}

#[derive(Debug)]
pub(super) struct LeftOut {
    pub name: String,
    pub reason: String,
}

#[derive(Debug)]
pub(super) struct ColumnDraft {
    pub name: String,
    pub empty: u64,
    pub could_be_key: bool,
    pub kind: KindDraft,
}

#[derive(Debug)]
pub(super) enum KindDraft {
    Text {
        pattern: Option<String>,
        one_of: Option<Vec<String>>,
        longest: usize,
    },
    Integer(Option<Range<Decimal>>),
    Decimal(NumberEvidence),
    Date {
        format: String,
        has_time: bool,
        range: Option<Range<Moment>>,
        other_format: Option<String>,
    },
}

impl KindDraft {
    pub fn text(evidence: &TextEvidence) -> Self {
        let one_of = evidence.closed_list();
        let pattern = match one_of {
            Some(_) => None,
            None => evidence.pattern(),
        };
        Self::Text {
            pattern,
            one_of,
            longest: evidence.longest,
        }
    }

    fn type_name(&self) -> &'static str {
        match self {
            Self::Text { .. } => "text",
            Self::Integer(_) => "integer",
            Self::Decimal(_) => "decimal",
            Self::Date {
                has_time: false, ..
            } => "date",
            Self::Date { has_time: true, .. } => "datetime",
        }
    }
}

impl Draft {
    pub fn rows(&self) -> u64 {
        self.rows
    }
}

impl fmt::Display for Draft {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let rows = counted(self.rows, "row", "rows");
        writeln!(
            out,
            "# Draft written from {rows}. Review it before using it."
        )?;
        writeln!(
            out,
            "# Limits seen in the file are commented out: keep the ones that must always hold."
        )?;
        self.file.write(out, &self.left_out)?;
        let key = self.columns.iter().position(|column| column.could_be_key);
        for (index, column) in self.columns.iter().enumerate() {
            column.write(out, self.rows, key == Some(index))?;
        }
        Ok(())
    }
}

impl FileDraft {
    fn write(&self, out: &mut fmt::Formatter<'_>, left_out: &[LeftOut]) -> fmt::Result {
        let plain = Self::default();
        let mut options = Vec::new();
        if self.delimiter != plain.delimiter {
            let delimiter = char::from(self.delimiter).to_string();
            options.push(format!("delimiter = {}", quoted(&delimiter)));
        }
        if self.encoding != plain.encoding {
            options.push(format!(
                "encoding = {}",
                quoted(&self.encoding.to_string().to_lowercase())
            ));
        }
        if let Some(OtherReading {
            text,
            chosen,
            other,
        }) = &self.other_reading
        {
            options.push(format!(
                "# Check the separators: \"{text}\" was read as {chosen}, but it could also be {other}."
            ));
        }
        if self.numbers.decimal != plain.numbers.decimal {
            let separator = self.numbers.decimal.to_string();
            options.push(format!("decimal_separator = {}", quoted(&separator)));
        }
        if let Some(separator) = self.numbers.thousands {
            let separator = separator.to_string();
            options.push(format!("thousands_separator = {}", quoted(&separator)));
        }
        if !self.null_values.is_empty() {
            options.push(format!("null_values = {}", list(&self.null_values)));
        }
        if self.final_newline {
            options.push("final_newline = true".to_owned());
        }
        for LeftOut { name, reason } in left_out {
            options.push(format!("# Left out: {}, {reason}.", quoted(name)));
        }
        if !left_out.is_empty() {
            options.push("extra_columns = \"allow\"".to_owned());
        }
        if !options.is_empty() {
            writeln!(out, "\n[file]\n{}", options.join("\n"))?;
        }
        Ok(())
    }
}

impl ColumnDraft {
    fn write(&self, out: &mut fmt::Formatter<'_>, rows: u64, is_key: bool) -> fmt::Result {
        writeln!(out, "\n[[column]]\nname = {}", quoted(&self.name))?;
        writeln!(out, "type = \"{}\"", self.kind.type_name())?;
        let mut seen = Vec::new();
        match &self.kind {
            KindDraft::Text {
                pattern,
                one_of,
                longest,
            } => {
                if let Some(pattern) = pattern {
                    writeln!(out, "pattern = {}", quoted(pattern))?;
                } else if let Some(one_of) = one_of {
                    writeln!(out, "one_of = {}", list(one_of))?;
                } else if *longest > 0 {
                    seen.push(format!("max_length = {longest}"));
                }
            }
            KindDraft::Integer(range) => seen.extend(range_options(*range, number)),
            KindDraft::Decimal(NumberEvidence { range, decimals }) => {
                match decimals {
                    Some(Decimals::Always(limit)) => writeln!(out, "max_decimals = {limit}")?,
                    Some(Decimals::UpTo(limit)) => seen.push(format!("max_decimals = {limit}")),
                    None => {}
                }
                seen.extend(range_options(*range, number));
            }
            KindDraft::Date {
                format,
                has_time,
                range,
                other_format,
            } => {
                if let Some(other) = other_format {
                    writeln!(out, "# Check the order: every value could also be {other}.")?;
                }
                writeln!(out, "format = \"{format}\"")?;
                let shown = if *has_time {
                    Moment::iso_datetime_text
                } else {
                    Moment::iso_date_text
                };
                seen.extend(range_options(*range, |moment| shown(&moment)));
            }
        }
        if is_key {
            writeln!(out, "unique = true")?;
        }
        if self.empty > 0 {
            writeln!(
                out,
                "required = false # empty in {} of {}",
                grouped(self.empty),
                counted(rows, "row", "rows")
            )?;
        }
        for option in seen {
            writeln!(out, "# {option}")?;
        }
        Ok(())
    }
}

fn range_options<T>(range: Option<Range<T>>, show: impl Fn(T) -> String) -> Vec<String> {
    range.map_or_else(Vec::new, |Range { min, max }| {
        vec![
            format!("min = {}", show(min)),
            format!("max = {}", show(max)),
        ]
    })
}

fn number(number: Decimal) -> String {
    if number.digits() > MAX_BARE_DIGITS {
        quoted(&number.to_string())
    } else {
        number.to_string()
    }
}

fn quoted(text: &str) -> String {
    Value::from(text).to_string()
}

fn list<T: AsRef<str>>(values: &[T]) -> String {
    let values: Vec<String> = values.iter().map(|value| quoted(value.as_ref())).collect();
    format!("[{}]", values.join(", "))
}
