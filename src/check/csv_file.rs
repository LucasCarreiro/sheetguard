use std::borrow::Cow;
use std::io::{self, BufRead, Read};

use crate::check::merge::Merger;
use crate::check::plan::Plan;
use crate::check::rows::{Part, RowChecker, SourceRow};
use crate::check::workers::in_order;
use crate::check::{Checked, Terms};
use crate::contract::{Column, Contract, ExtraColumns, FileRules};
use crate::csv::{Block, Blocks, Damage, ReadError, Record};
use crate::encoding::{ByteOrderMark, Encoding, strip_byte_order_mark};
use crate::layout::{Layout, likely_delimiter};
use crate::report::{Location, Report, Rule, Sample, Stop, Unit};
use crate::row::Value;
use crate::rules::Violation;
use crate::wording::counted;

const MAX_EXTRA_COLUMNS: usize = 1_000;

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
    let mut header = Record::default();
    let Some(first) = read_header(&mut blocks, &mut header, &mut report)? else {
        return Ok(report.into());
    };
    let names: Vec<String> = header
        .fields()
        .map(|field| readable(encoding, field).into_owned())
        .collect();
    let layout = Layout::resolve(&names, contract);
    if let Some(stop) = reject_header(&names, &layout, contract) {
        report.blank_lines += first.blank_lines();
        report.stop = Some(stop);
        return Ok(report.into());
    }
    report.columns = layout.problems;

    let plan = Plan::new(terms, names, layout.bindings, Unit::Line);
    let mut merger = Merger::new(&plan, report);
    let mut checker = RowChecker::new(&plan);
    check_quotes(&header, &mut checker);
    check_ending(&header, &mut checker);
    let _ = merger.add(Ok(checker.take_part()));
    in_order(
        terms.options.threads,
        std::iter::once(Ok(first)).chain(blocks),
        || RowChecker::new(&plan),
        |checker, block| check_block(checker, &block?, &header),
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

fn reject_header(names: &[String], layout: &Layout, contract: &Contract) -> Option<Stop> {
    let expected = contract.columns.len();
    if layout.bindings.is_empty() {
        return Some(match likely_delimiter(names, contract) {
            Some(found) => Stop::OtherDelimiter {
                found,
                expected: char::from(contract.file.delimiter),
            },
            None => Stop::NoKnownColumn,
        });
    }
    let is_too_wide = contract.file.extra_columns == ExtraColumns::Reject
        && names.len() > expected + MAX_EXTRA_COLUMNS;
    is_too_wide.then_some(Stop::TooManyColumns {
        found: names.len(),
        expected,
    })
}

fn stop_for(error: ReadError) -> io::Result<Stop> {
    match error {
        ReadError::Io(error) => Err(error),
        ReadError::UnclosedQuote(quote) => Ok(Stop::UnclosedQuote(quote)),
        ReadError::RecordTooLong { line, cause } => Ok(Stop::RowTooLong { line, cause }),
    }
}

fn check_block(checker: &mut RowChecker, block: &Block, header: &Record) -> io::Result<Part> {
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
        if let Some(damage) = record.damage(header) {
            let location = Location::line(record.first_line());
            checker.add_row_problem(damage.into(), location, || Sample {
                location,
                values: Vec::new(),
                note: describe_damage(damage, &record),
            });
            continue;
        }
        check_ending(&record, checker);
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
    let encoding = checker.plan.terms.contract.file.encoding;
    for &(field, misquote) in record.misquoted() {
        let location = Location::line(record.line(field));
        checker.add_row_problem(Rule::Quoting, location, || {
            let name = names.get(field).map_or("no name", String::as_str);
            Sample::of(
                location,
                &readable(encoding, record.field(field)),
                Some(format!("column {}, {name}: {misquote}", field + 1)),
            )
        });
    }
}

fn check_ending(record: &Record, checker: &mut RowChecker) {
    if checker.plan.terms.contract.file.final_newline && record.is_unfinished() {
        let location = Location::line(record.last_line());
        checker.add_row_problem(Rule::FinalNewline, location, || Sample {
            location,
            values: Vec::new(),
            note: None,
        });
    }
}

fn describe_damage(damage: Damage, record: &Record) -> Option<String> {
    match damage {
        Damage::NullBytes => {
            let count = record.null_bytes() as u64;
            Some(counted(count, "null byte", "null bytes"))
        }
        Damage::FieldCount => {
            let mut note = counted(record.len() as u64, "field", "fields");
            if record.last_line() > record.first_line() {
                note += &format!(", row runs to line {}", record.last_line());
            }
            if record.is_unfinished() {
                note += ", the file ends here without a line break";
            }
            Some(note)
        }
        Damage::RepeatedHeader => None,
    }
}
