mod csv_column;
mod draft;
mod evidence;
mod notation;
mod shape;
mod sniff;
mod stored_column;

use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::io::{self, BufRead};

use crate::csv::{Damage, Misquote, OpenQuote, ReadError, Reader, Record};
use crate::encoding::{ByteOrderMark, DecodeError, Encoding, read_utf8, strip_byte_order_mark};
use crate::input::{Input, OtherFormat};
use crate::keys::KEY_MEMORY;
use crate::table::{Table, TableError};
use crate::wording::grouped;
use csv_column::{CsvColumn, NULL_MARKERS};
pub use draft::Draft;
use draft::{FileDraft, LeftOut};
use notation::{DateLayout, NUMBER_FORMATS, Notation};
use sniff::sniff_delimiter;
use stored_column::StoredColumn;

const MAX_COLUMNS: usize = 5_000;

#[derive(Debug, thiserror::Error)]
pub enum InferError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("the file is empty")]
    Empty,
    #[error("the file {0}")]
    OtherFormat(OtherFormat),
    #[error("the file has no rows to learn from")]
    NoRows,
    #[error("the file is UTF-16, which is not supported")]
    Utf16,
    #[error("columns {first} and {second} are both called `{name}`")]
    RepeatedColumn {
        name: String,
        first: usize,
        second: usize,
    },
    #[error("the header has {} columns, line breaks may be missing", grouped(*.0 as u64))]
    TooManyColumns(usize),
    #[error("line {0} is the header again, as if two files had been joined")]
    RepeatedHeader(u64),
    #[error("line {0} has null bytes, as if part of the file had never been written")]
    NullBytes(u64),
    #[error("the header has {expected} fields and line {line} has {found}")]
    FieldCount {
        line: u64,
        found: usize,
        expected: usize,
    },
    #[error("line {line}, column {column}: {problem}")]
    Quoting {
        line: u64,
        column: usize,
        problem: Misquote,
    },
    #[error("line {line}: {error}")]
    Undecodable { line: u64, error: DecodeError },
    #[error("line {utf8} only makes sense as UTF-8 and line {other} is not UTF-8")]
    MixedEncodings { utf8: u64, other: u64 },
    #[error("the quote opened at {0} is never closed")]
    UnclosedQuote(OpenQuote),
    #[error("the row starting at line {0} is too long to be a row")]
    RowTooLong(u64),
    #[error("the file starts like Parquet but cannot be read: {0}")]
    BrokenParquet(String),
    #[error("none of the columns can be described by a contract")]
    NoUsableColumn,
}

impl From<ReadError> for InferError {
    fn from(error: ReadError) -> Self {
        match error {
            ReadError::Io(error) => Self::Io(error),
            ReadError::UnclosedQuote(quote) => Self::UnclosedQuote(quote),
            ReadError::RecordTooLong { line, .. } => Self::RowTooLong(line),
        }
    }
}

impl From<TableError> for InferError {
    fn from(error: TableError) -> Self {
        match error {
            TableError::Io(error) => Self::Io(error),
            TableError::Unreadable(problem) => Self::BrokenParquet(problem),
        }
    }
}

pub fn infer(input: Input<impl BufRead + Send>) -> Result<Draft, InferError> {
    match input {
        Input::Csv(input) => infer_csv(input),
        Input::Parquet(file) => infer_parquet(file),
        Input::Other(format) => Err(InferError::OtherFormat(format)),
    }
}

fn infer_csv(input: impl BufRead + Send) -> Result<Draft, InferError> {
    let (mark, input) = strip_byte_order_mark(input)?;
    if mark == Some(ByteOrderMark::Utf16) {
        return Err(InferError::Utf16);
    }
    let (delimiter, input) = sniff_delimiter(input)?;
    let mut reader = Reader::new(input, delimiter);
    let mut header = Record::default();
    let mut decoder = Decoder::default();
    if !reader.read(&mut header)? {
        return Err(InferError::Empty);
    }
    let names = decoder.read_header(&header)?;
    let layouts = DateLayout::all();
    let key_memory = KEY_MEMORY / names.len();
    let mut columns: Vec<CsvColumn> = names
        .iter()
        .map(|_| CsvColumn::new(&layouts, key_memory))
        .collect();
    let mut rows = 0;
    let mut record = Record::default();
    let mut final_newline = false;
    while reader.read(&mut record)? {
        rows += 1;
        final_newline = !record.is_unfinished();
        reject_misquoted(&record)?;
        reject_damaged(&record, &header)?;
        for (index, column) in columns.iter_mut().enumerate() {
            column.add(decoder.read(&record, index)?, &layouts);
        }
    }
    if rows == 0 {
        return Err(InferError::NoRows);
    }

    let notation = Notation::resolve(&columns, &layouts, delimiter);
    let nulls: BTreeSet<usize> = columns
        .iter()
        .flat_map(|column| column.null_markers(&notation))
        .collect();
    let columns = names
        .into_iter()
        .zip(columns)
        .map(|(name, column)| column.into_draft(name, &notation, &layouts, &nulls))
        .collect::<io::Result<_>>()?;
    Ok(Draft {
        rows,
        file: FileDraft {
            delimiter,
            encoding: decoder.encoding(),
            numbers: NUMBER_FORMATS[notation.numbers],
            other_reading: notation.other_reading,
            null_values: nulls.iter().map(|&marker| NULL_MARKERS[marker]).collect(),
            final_newline,
        },
        columns,
        left_out: Vec::new(),
    })
}

fn infer_parquet(file: File) -> Result<Draft, InferError> {
    let table = Table::open(file)?;
    let fields = table.fields();
    let names: Vec<String> = fields.iter().map(|field| field.name.clone()).collect();
    reject_repeated(&names)?;
    let readable: Vec<usize> = (0..fields.len())
        .filter(|&field| fields[field].is_readable())
        .collect();
    let key_memory = KEY_MEMORY / fields.len().max(1);
    let mut columns: Vec<StoredColumn> = fields
        .iter()
        .map(|field| StoredColumn::new(field, key_memory))
        .collect();
    let mut rows = 0;
    table.read(&readable, |batch| {
        rows += batch.rows as u64;
        for (&field, cells) in readable.iter().zip(&batch.columns) {
            for (cell, row) in cells.iter().zip(batch.first_row..) {
                columns[field].add(cell, row);
            }
        }
    })?;
    if rows == 0 {
        return Err(InferError::NoRows);
    }
    let mut described = Vec::new();
    let mut left_out = Vec::new();
    for (column, field) in columns.into_iter().zip(fields) {
        match column.into_draft(field)? {
            Ok(draft) => described.push(draft),
            Err(reason) => left_out.push(LeftOut {
                name: field.name.clone(),
                reason,
            }),
        }
    }
    if described.is_empty() {
        return Err(InferError::NoUsableColumn);
    }
    Ok(Draft {
        rows,
        file: FileDraft::default(),
        columns: described,
        left_out,
    })
}

fn reject_misquoted(record: &Record) -> Result<(), InferError> {
    match record.misquoted() {
        [] => Ok(()),
        &[(field, problem), ..] => Err(InferError::Quoting {
            line: record.line(field),
            column: field + 1,
            problem,
        }),
    }
}

fn reject_damaged(record: &Record, header: &Record) -> Result<(), InferError> {
    let line = record.first_line();
    match record.damage(header) {
        None => Ok(()),
        Some(Damage::NullBytes) => Err(InferError::NullBytes(line)),
        Some(Damage::RepeatedHeader) => Err(InferError::RepeatedHeader(line)),
        Some(Damage::FieldCount) => Err(InferError::FieldCount {
            line,
            found: record.len(),
            expected: header.len(),
        }),
    }
}

fn reject_repeated(names: &[String]) -> Result<(), InferError> {
    let mut positions = HashMap::with_capacity(names.len());
    for (second, name) in names.iter().enumerate() {
        if let Some(first) = positions.insert(name, second) {
            return Err(InferError::RepeatedColumn {
                name: name.clone(),
                first: first + 1,
                second: second + 1,
            });
        }
    }
    Ok(())
}

#[derive(Debug, Default)]
struct Decoder {
    utf8: Option<u64>,
    other: Option<u64>,
    scratch: String,
}

impl Decoder {
    fn read_header(&mut self, record: &Record) -> Result<Vec<String>, InferError> {
        reject_misquoted(record)?;
        if record.len() > MAX_COLUMNS {
            return Err(InferError::TooManyColumns(record.len()));
        }
        if record.null_bytes() > 0 {
            return Err(InferError::NullBytes(record.first_line()));
        }
        let names = (0..record.len())
            .map(|field| self.read(record, field).map(str::to_owned))
            .collect::<Result<Vec<_>, _>>()?;
        reject_repeated(&names)?;
        Ok(names)
    }

    fn read<'a>(&'a mut self, record: &'a Record, field: usize) -> Result<&'a str, InferError> {
        let bytes = record.field(field);
        let line = record.line(field);
        let text = read_utf8(bytes);
        match &text {
            Ok(text) if text.is_ascii() => {}
            Ok(_) => {
                self.utf8.get_or_insert(line);
            }
            Err(_) => {
                self.other.get_or_insert(line);
            }
        }
        if let (Some(utf8), Some(other)) = (self.utf8, self.other) {
            return Err(InferError::MixedEncodings { utf8, other });
        }
        text.or_else(|_| Encoding::Windows1252.decode(bytes, &mut self.scratch))
            .map_err(|error| InferError::Undecodable { line, error })
    }

    fn encoding(&self) -> Encoding {
        match self.other {
            Some(_) => Encoding::Windows1252,
            None => Encoding::Utf8,
        }
    }
}
