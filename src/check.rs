use std::io::{self, BufRead};

use crate::contract::Contract;
use crate::csv::{ReadError, Reader, Record};
use crate::encoding::{ByteOrderMark, Encoding, strip_byte_order_mark};
use crate::layout::{Binding, Layout, likely_delimiter};
use crate::report::{Place, Recorder, Report, Rule, Sample, Stop, Subject};
use crate::rules::Violation;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub samples: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self { samples: 5 }
    }
}

pub fn check<R: BufRead>(input: R, contract: &Contract, options: Options) -> io::Result<Report> {
    let mut report = Report::default();
    let (mark, input) = strip_byte_order_mark(input)?;
    report.stop = reject_mark(mark, contract.file.encoding);
    if report.stop.is_some() {
        return Ok(report);
    }
    let mut reader = Reader::new(input, contract.file.delimiter);
    match check_records(&mut reader, contract, options, &mut report) {
        Ok(()) => {}
        Err(ReadError::Io(error)) => return Err(error),
        Err(ReadError::UnclosedQuote(quote)) => report.stop = Some(Stop::UnclosedQuote(quote)),
        Err(ReadError::RecordTooLong { line, open_quote }) => {
            report.stop = Some(Stop::RowTooLong { line, open_quote });
        }
    }
    report.blank_lines = reader.blank_lines();
    if report.stop.is_none() && report.rows < contract.file.min_rows {
        report.missing_rows = Some(contract.file.min_rows);
    }
    Ok(report)
}

fn reject_mark(mark: Option<ByteOrderMark>, encoding: Encoding) -> Option<Stop> {
    match (mark, encoding) {
        (Some(ByteOrderMark::Utf16), _) => Some(Stop::Utf16(encoding)),
        (Some(ByteOrderMark::Utf8), Encoding::Windows1252) => Some(Stop::UnexpectedUtf8(encoding)),
        (Some(ByteOrderMark::Utf8), Encoding::Utf8) | (None, _) => None,
    }
}

fn check_records<R: BufRead>(
    reader: &mut Reader<R>,
    contract: &Contract,
    options: Options,
    report: &mut Report,
) -> Result<(), ReadError> {
    let mut record = Record::default();
    if !reader.read(&mut record)? {
        report.stop = Some(Stop::Empty);
        return Ok(());
    }
    let header = read_header(&record, contract.file.encoding);
    let layout = Layout::resolve(&header, contract);
    if layout.bindings.is_empty() {
        report.stop = Some(match likely_delimiter(&header, contract) {
            Some(found) => Stop::OtherDelimiter {
                found,
                expected: char::from(contract.file.delimiter),
            },
            None => Stop::NoKnownColumn,
        });
        return Ok(());
    }
    report.header = layout.problems;

    let mut rows = RowChecker {
        contract,
        header: &header,
        bindings: &layout.bindings,
        recorder: Recorder::new(options.samples),
        scratch: String::new(),
    };
    rows.check_quotes(&record);
    let outcome = loop {
        match reader.read(&mut record) {
            Ok(true) => {
                report.rows += 1;
                rows.check(&record);
            }
            Ok(false) => break Ok(()),
            Err(error) => break Err(error),
        }
    };
    let column_at = |field: usize| {
        layout
            .bindings
            .iter()
            .find(|binding| binding.field == field)
            .map(|binding| &contract.columns[binding.column])
    };
    report.findings = rows.recorder.into_findings(|place, rule| {
        let column = match place {
            Place::Rows => None,
            Place::Field(field) => column_at(field).map(|column| (field, column)),
        };
        match column {
            None => (Subject::Rows, row_expectation(rule, header.len())),
            Some((field, column)) => (
                Subject::Column {
                    name: column.name.clone(),
                    position: field + 1,
                },
                column.expectation(rule),
            ),
        }
    });
    outcome
}

fn read_header(record: &Record, encoding: Encoding) -> Vec<String> {
    let mut scratch = String::new();
    record
        .fields()
        .map(|field| match encoding.decode(field, &mut scratch) {
            Ok(name) => name.to_owned(),
            Err(_) => String::from_utf8_lossy(field).into_owned(),
        })
        .collect()
}

fn row_expectation(rule: Rule, width: usize) -> String {
    match rule {
        Rule::FieldCount => format!("wrong number of fields, the header has {width}"),
        Rule::Quoting => "quotes in the wrong place".to_owned(),
        other => other.name().to_owned(),
    }
}

struct RowChecker<'a> {
    contract: &'a Contract,
    header: &'a [String],
    bindings: &'a [Binding],
    recorder: Recorder,
    scratch: String,
}

impl RowChecker<'_> {
    fn check(&mut self, record: &Record) {
        self.check_quotes(record);
        if record.len() != self.header.len() {
            self.recorder
                .add(Place::Rows, Rule::FieldCount, || field_count_sample(record));
            return;
        }
        for &binding in self.bindings {
            if !record.is_misquoted(binding.field) {
                self.check_cell(record, binding);
            }
        }
    }

    fn check_quotes(&mut self, record: &Record) {
        for &(field, misquote) in record.misquoted() {
            self.recorder.add(Place::Rows, Rule::Quoting, || {
                let name = self.header.get(field).map_or("no name", String::as_str);
                Sample::of(
                    record.line(field),
                    &String::from_utf8_lossy(record.field(field)),
                    Some(format!("column {}, {name}: {misquote}", field + 1)),
                )
            });
        }
    }

    fn check_cell(&mut self, record: &Record, Binding { column, field }: Binding) {
        let place = Place::Field(field);
        let line = record.line(field);
        let column = &self.contract.columns[column];
        let file = &self.contract.file;
        let bytes = record.field(field);
        let recorder = &mut self.recorder;
        let text = match file.encoding.decode(bytes, &mut self.scratch) {
            Ok(text) => text,
            Err(error) => {
                let violation = Violation::Undecodable(error);
                recorder.add(place, violation.rule(), || {
                    Sample::of(line, &String::from_utf8_lossy(bytes), violation.note())
                });
                return;
            }
        };
        let trimmed = text.trim();
        if trimmed.is_empty() || file.null_values.iter().any(|null| null == trimmed) {
            if column.required {
                let violation = Violation::Missing;
                recorder.add(place, violation.rule(), || {
                    Sample::of(line, text, violation.note())
                });
            }
            return;
        }
        column.check(text, &file.numbers, |violation| {
            recorder.add(place, violation.rule(), || {
                Sample::of(line, text, violation.note())
            });
        });
    }
}

fn field_count_sample(record: &Record) -> Sample {
    let fields = match record.len() {
        1 => "1 field".to_owned(),
        count => format!("{count} fields"),
    };
    let (first, last) = (record.first_line(), record.last_line());
    let note = if last > first {
        format!("{fields}, row runs to line {last}")
    } else {
        fields
    };
    Sample {
        line: first,
        value: None,
        note: Some(note),
    }
}
