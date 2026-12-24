use std::io::{self, BufRead};

use crate::contract::{Contract, Reference, Severity};
use crate::csv::{ReadError, Reader, Record};
use crate::encoding::{ByteOrderMark, Encoding, strip_byte_order_mark};
use crate::keys::KeySet;
use crate::layout::{Binding, Layout, likely_delimiter};
use crate::report::{Finding, Place, Recorder, Report, Rule, Sample, Stop, Subject};
use crate::row::Row;
use crate::row_check::RowCheck;
use crate::rules::Violation;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub samples: usize,
    pub strict: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            samples: 5,
            strict: false,
        }
    }
}

impl Options {
    fn severity(self, declared: Severity) -> Severity {
        if self.strict {
            Severity::Error
        } else {
            declared
        }
    }
}

#[derive(Debug)]
pub struct Checker {
    contract: Contract,
    references: Vec<KeySet>,
    options: Options,
}

impl Checker {
    pub fn new<E>(
        contract: Contract,
        options: Options,
        load: impl FnMut(&Reference) -> Result<KeySet, E>,
    ) -> Result<Self, E> {
        let references = contract
            .references
            .iter()
            .map(load)
            .collect::<Result<_, _>>()?;
        Ok(Self {
            contract,
            references,
            options,
        })
    }

    pub fn check(&self, input: impl BufRead) -> io::Result<Report> {
        check_rows(
            input,
            &self.contract,
            &self.references,
            self.options,
            |_| {},
        )
    }
}

pub fn check_rows(
    input: impl BufRead,
    contract: &Contract,
    references: &[KeySet],
    options: Options,
    visit: impl FnMut(&Row),
) -> io::Result<Report> {
    let mut report = Report::default();
    let (mark, input) = strip_byte_order_mark(input)?;
    report.stop = reject_mark(mark, contract.file.encoding);
    if report.stop.is_some() {
        return Ok(report);
    }
    let mut reader = Reader::new(input, contract.file.delimiter);
    match check_records(
        &mut reader,
        contract,
        references,
        options,
        visit,
        &mut report,
    ) {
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
    references: &[KeySet],
    options: Options,
    mut visit: impl FnMut(&Row),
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
        options,
        header: &header,
        bindings: &layout.bindings,
        recorder: Recorder::new(options.samples),
        row_checks: RowCheck::all(contract, references, &layout.bindings),
        row: Row::new(contract.columns.len()),
        key: Vec::new(),
        scratch: String::new(),
    };
    rows.check_quotes(&record);
    let outcome = loop {
        match reader.read(&mut record) {
            Ok(true) => {
                report.rows += 1;
                rows.check(&record);
                visit(&rows.row);
            }
            Ok(false) => break Ok(()),
            Err(error) => break Err(error),
        }
    };
    report.findings = rows.into_findings();
    outcome
}

fn read_header(record: &Record, encoding: Encoding) -> Vec<String> {
    let mut scratch = String::new();
    record
        .fields()
        .map(|field| readable(encoding, field, &mut scratch))
        .collect()
}

fn readable(encoding: Encoding, field: &[u8], scratch: &mut String) -> String {
    match encoding.decode(field, scratch) {
        Ok(text) => text.to_owned(),
        Err(_) => String::from_utf8_lossy(field).into_owned(),
    }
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
    options: Options,
    header: &'a [String],
    bindings: &'a [Binding],
    recorder: Recorder,
    row_checks: Vec<RowCheck<'a>>,
    row: Row,
    key: Vec<u8>,
    scratch: String,
}

impl RowChecker<'_> {
    fn check(&mut self, record: &Record) {
        self.row.clear();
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
        self.check_row(record);
    }

    fn check_row(&mut self, record: &Record) {
        for check in &mut self.row_checks {
            let line = check.line(record);
            let Some(failure) = check.failure(&self.row, line, &mut self.key) else {
                continue;
            };
            let encoding = self.contract.file.encoding;
            let scratch = &mut self.scratch;
            check.tally.add(self.options.samples, || {
                let values = check
                    .fields
                    .iter()
                    .map(|&field| readable(encoding, record.field(field), scratch));
                Sample::of_many(line, values, failure.note())
            });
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
        let rules = &self.contract.columns[column];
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
            if rules.required {
                let violation = Violation::Missing;
                recorder.add(place, violation.rule(), || {
                    Sample::of(line, text, violation.note())
                });
            } else {
                self.row.set_empty(column);
            }
            return;
        }
        let value = rules.check(text, &file.numbers, |violation| {
            recorder.add(place, violation.rule(), || {
                Sample::of(line, text, violation.note())
            });
        });
        if let Some(value) = value {
            self.row.set(column, value);
        }
    }

    fn into_findings(self) -> Vec<Finding> {
        let Self {
            contract,
            options,
            header,
            bindings,
            ..
        } = self;
        let mut findings: Vec<(Vec<usize>, Finding)> = Vec::new();
        for (place, rule, tally) in self.recorder.into_tallies() {
            let bound = match place {
                Place::Rows => None,
                Place::Field(field) => bindings.iter().find(|binding| binding.field == field),
            };
            let (fields, severity, expectation) = match bound {
                None => (vec![], Severity::Error, row_expectation(rule, header.len())),
                Some(binding) => {
                    let column = &contract.columns[binding.column];
                    let severity = options.severity(column.severity);
                    (vec![binding.field], severity, column.expectation(rule))
                }
            };
            let finding = tally.into_finding(subject(header, &fields), rule, severity, expectation);
            findings.extend(finding.map(|finding| (fields, finding)));
        }
        for check in self.row_checks {
            let (rule, expectation) = (check.rule(), check.expectation());
            let severity = options.severity(check.severity);
            let subject = subject(header, &check.fields);
            let finding = check
                .tally
                .into_finding(subject, rule, severity, expectation);
            findings.extend(finding.map(|finding| (check.fields, finding)));
        }
        findings
            .sort_by(|(left, _), (right, _)| (left.len() > 1, left).cmp(&(right.len() > 1, right)));
        findings.into_iter().map(|(_, finding)| finding).collect()
    }
}

fn subject(header: &[String], fields: &[usize]) -> Subject {
    match fields {
        [] => Subject::Rows,
        [field] => Subject::Column {
            name: header[*field].clone(),
            position: field + 1,
        },
        several => Subject::Columns(several.iter().map(|&field| header[field].clone()).collect()),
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
        values: Vec::new(),
        note: Some(note),
    }
}
