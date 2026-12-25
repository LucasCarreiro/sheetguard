use std::io::{self, BufRead};

use crate::check::Terms;
use crate::check::rows::{RowChecker, SourceRow};
use crate::contract::{Column, FileRules};
use crate::csv::{ReadError, Reader, Record};
use crate::encoding::{ByteOrderMark, Encoding, strip_byte_order_mark};
use crate::layout::{Layout, likely_delimiter};
use crate::report::{Location, Report, Rule, Sample, Stop};
use crate::row::{Row, Value};
use crate::rules::Violation;

pub fn check_csv(
    input: impl BufRead,
    terms: Terms,
    visit: impl FnMut(&Row),
    report: &mut Report,
) -> io::Result<()> {
    let (mark, input) = strip_byte_order_mark(input)?;
    report.stop = reject_mark(mark, terms.contract.file.encoding);
    if report.stop.is_some() {
        return Ok(());
    }
    let mut reader = Reader::new(input, terms.contract.file.delimiter);
    match check_records(&mut reader, terms, visit, report) {
        Ok(()) => {}
        Err(ReadError::Io(error)) => return Err(error),
        Err(ReadError::UnclosedQuote(quote)) => report.stop = Some(Stop::UnclosedQuote(quote)),
        Err(ReadError::RecordTooLong { line, open_quote }) => {
            report.stop = Some(Stop::RowTooLong { line, open_quote });
        }
    }
    report.blank_lines = reader.blank_lines();
    Ok(())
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
    terms: Terms,
    mut visit: impl FnMut(&Row),
    report: &mut Report,
) -> Result<(), ReadError> {
    let contract = terms.contract;
    let encoding = contract.file.encoding;
    let mut record = Record::default();
    if !reader.read(&mut record)? {
        report.stop = Some(Stop::Empty);
        return Ok(());
    }
    let header: Vec<String> = record
        .fields()
        .map(|field| readable(encoding, field))
        .collect();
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
    report.columns = layout.problems;

    let mut checker = RowChecker::new(terms, &header, &layout.bindings);
    let mut scratch = String::new();
    check_quotes(&record, &header, &mut checker);
    let outcome = loop {
        match reader.read(&mut record) {
            Ok(true) => {}
            Ok(false) => break Ok(()),
            Err(error) => break Err(error),
        }
        report.rows += 1;
        checker.start_row();
        check_quotes(&record, &header, &mut checker);
        if record.len() == header.len() {
            let source = CsvRow {
                record: &record,
                encoding,
            };
            for &binding in &layout.bindings {
                if !record.is_misquoted(binding.field) {
                    let column = &contract.columns[binding.column];
                    let bytes = record.field(binding.field);
                    let cell = read_cell(bytes, column, &contract.file, &mut scratch);
                    checker.check_cell(binding, cell, &source);
                }
            }
            checker.finish_row(&source);
        } else {
            checker.add_row_problem(Rule::FieldCount, || field_count_sample(&record));
        }
        visit(checker.row());
    };
    report.findings = checker.into_findings();
    outcome
}

struct CsvRow<'a> {
    record: &'a Record,
    encoding: Encoding,
}

impl SourceRow for CsvRow<'_> {
    fn location(&self, field: Option<usize>) -> Location {
        Location::line(match field {
            Some(field) => self.record.line(field),
            None => self.record.first_line(),
        })
    }

    fn shown(&self, field: usize) -> String {
        readable(self.encoding, self.record.field(field))
    }
}

fn readable(encoding: Encoding, field: &[u8]) -> String {
    match encoding.decode(field, &mut String::new()) {
        Ok(text) => text.to_owned(),
        Err(_) => String::from_utf8_lossy(field).into_owned(),
    }
}

fn read_cell<'a>(
    bytes: &'a [u8],
    column: &Column,
    file: &FileRules,
    scratch: &'a mut String,
) -> Result<Option<Value<'a>>, Violation> {
    let text = file
        .encoding
        .decode(bytes, scratch)
        .map_err(Violation::Undecodable)?;
    if file.is_empty(text) {
        return Ok(None);
    }
    column.read(text, &file.numbers).map(Some)
}

fn check_quotes(record: &Record, header: &[String], checker: &mut RowChecker) {
    for &(field, misquote) in record.misquoted() {
        checker.add_row_problem(Rule::Quoting, || {
            let name = header.get(field).map_or("no name", String::as_str);
            Sample::of(
                Location::line(record.line(field)),
                &String::from_utf8_lossy(record.field(field)),
                Some(format!("column {}, {name}: {misquote}", field + 1)),
            )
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
        location: Location::line(first),
        values: Vec::new(),
        note: Some(note),
    }
}
