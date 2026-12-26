use std::borrow::Cow;
use std::io::{self, BufRead, Read};

use crate::check::merge::Merger;
use crate::check::plan::Plan;
use crate::check::rows::{Part, RowChecker, SourceRow};
use crate::check::workers::in_order;
use crate::check::{Checked, Terms};
use crate::contract::{Column, FileRules};
use crate::csv::{Block, Blocks, ReadError, Record};
use crate::encoding::{ByteOrderMark, Encoding, strip_byte_order_mark};
use crate::layout::{Layout, likely_delimiter};
use crate::report::{Location, Report, Rule, Sample, Stop, Unit};
use crate::row::Value;
use crate::rules::Violation;

pub fn check_csv(
    input: impl BufRead + Send,
    terms: Terms,
    block_bytes: usize,
) -> io::Result<Checked> {
    let contract = terms.contract;
    let encoding = contract.file.encoding;
    let (mark, input) = strip_byte_order_mark(input)?;
    if let Some(stop) = reject_mark(mark, encoding) {
        return Ok(Report::from(stop).into());
    }
    let mut blocks = Blocks::new(input, contract.file.delimiter, block_bytes);
    let mut report = Report::default();
    let mut record = Record::default();
    let Some(first) = read_header(&mut blocks, &mut record, &mut report)? else {
        return Ok(report.into());
    };
    let header: Vec<String> = record
        .fields()
        .map(|field| readable(encoding, field).into_owned())
        .collect();
    let layout = Layout::resolve(&header, contract);
    if layout.bindings.is_empty() {
        report.blank_lines += first.blank_lines();
        report.stop = Some(match likely_delimiter(&header, contract) {
            Some(found) => Stop::OtherDelimiter {
                found,
                expected: char::from(contract.file.delimiter),
            },
            None => Stop::NoKnownColumn,
        });
        return Ok(report.into());
    }
    report.columns = layout.problems;

    let plan = Plan::new(terms, header, layout.bindings, Unit::Line);
    let mut merger = Merger::new(&plan, report);
    let mut checker = RowChecker::new(&plan);
    check_quotes(&record, &mut checker);
    let _ = merger.add(Ok(checker.take_part()));
    in_order(
        terms.options.threads,
        std::iter::once(Ok(first)).chain(blocks),
        || RowChecker::new(&plan),
        |checker, block| check_block(checker, &block?),
        |part| merger.add(part),
    );
    merger.finish()
}

fn reject_mark(mark: Option<ByteOrderMark>, encoding: Encoding) -> Option<Stop> {
    match (mark, encoding) {
        (Some(ByteOrderMark::Utf16), _) => Some(Stop::Utf16(encoding)),
        (Some(ByteOrderMark::Utf8), Encoding::Windows1252) => Some(Stop::UnexpectedUtf8(encoding)),
        (Some(ByteOrderMark::Utf8), Encoding::Utf8) | (None, _) => None,
    }
}

fn read_header(
    blocks: &mut Blocks<impl Read>,
    header: &mut Record,
    report: &mut Report,
) -> io::Result<Option<Block>> {
    for block in blocks {
        let mut block = block?;
        let found = block.take_record(header);
        if let Ok(true) = found {
            return Ok(Some(block));
        }
        report.blank_lines += block.blank_lines();
        if let Err(error) = found {
            report.stop = Some(stop_for(error)?);
            return Ok(None);
        }
    }
    report.stop = Some(Stop::Empty);
    Ok(None)
}

fn stop_for(error: ReadError) -> io::Result<Stop> {
    match error {
        ReadError::Io(error) => Err(error),
        ReadError::UnclosedQuote(quote) => Ok(Stop::UnclosedQuote(quote)),
        ReadError::RecordTooLong { line, open_quote } => Ok(Stop::RowTooLong { line, open_quote }),
    }
}

fn check_block(checker: &mut RowChecker, block: &Block) -> io::Result<Part> {
    let plan = checker.plan;
    let file = &plan.terms.contract.file;
    let mut reader = block.reader();
    let mut record = Record::default();
    let mut scratch = String::new();
    let stop = loop {
        match reader.read(&mut record) {
            Ok(true) => {}
            Ok(false) => break None,
            Err(error) => break Some(stop_for(error)?),
        }
        checker.start_row();
        check_quotes(&record, checker);
        if record.len() != plan.names.len() {
            let location = Location::line(record.first_line());
            checker.add_row_problem(Rule::FieldCount, location, || field_count_sample(&record));
            continue;
        }
        let source = CsvRow {
            record: &record,
            encoding: file.encoding,
        };
        for &binding in &plan.bindings {
            if !record.is_misquoted(binding.field) {
                let bytes = record.field(binding.field);
                let cell = read_cell(bytes, checker.column(binding), file, &mut scratch);
                checker.check_cell(binding, cell, &source);
            }
        }
        checker.finish_row(&source);
    };
    Ok(Part {
        blank_lines: reader.blank_lines(),
        stop,
        ..checker.take_part()
    })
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

    fn shown(&self, field: usize) -> Cow<'_, str> {
        readable(self.encoding, self.record.field(field))
    }
}

fn readable(encoding: Encoding, field: &[u8]) -> Cow<'_, str> {
    let mut decoded = String::new();
    match encoding.decode(field, &mut decoded) {
        Ok(_) if encoding == Encoding::Windows1252 => decoded.into(),
        _ => String::from_utf8_lossy(field),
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

fn check_quotes(record: &Record, checker: &mut RowChecker) {
    let names = &checker.plan.names;
    for &(field, misquote) in record.misquoted() {
        let location = Location::line(record.line(field));
        checker.add_row_problem(Rule::Quoting, location, || {
            let name = names.get(field).map_or("no name", String::as_str);
            Sample::of(
                location,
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
