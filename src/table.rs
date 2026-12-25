mod cell;
mod schema;

use std::fs::File;
use std::io;
use std::panic::{self, AssertUnwindSafe};

use parquet::column::reader::{ColumnReader, ColumnReaderImpl};
use parquet::data_type::DataType;
use parquet::errors::ParquetError;
use parquet::file::reader::{FileReader, RowGroupReader, SerializedFileReader};

pub use cell::Cell;
use cell::{Decoder, legacy_timestamp};
pub use schema::StoredType;
use schema::classify;

const ROWS_PER_BATCH: usize = 1_024;

#[derive(Debug, thiserror::Error)]
pub enum TableError {
    #[error(transparent)]
    Io(io::Error),
    #[error("{0}")]
    Unreadable(String),
}

impl From<ParquetError> for TableError {
    fn from(error: ParquetError) -> Self {
        match error {
            ParquetError::General(message)
            | ParquetError::EOF(message)
            | ParquetError::NYI(message) => Self::Unreadable(message),
            ParquetError::External(source) => match source.downcast::<io::Error>() {
                Ok(error) if came_from_the_system(&error) => Self::Io(*error),
                Ok(error) => Self::Unreadable(error.to_string()),
                Err(other) => Self::Unreadable(other.to_string()),
            },
            other => Self::Unreadable(other.to_string()),
        }
    }
}

impl TableError {
    fn damaged(problem: &str) -> Self {
        Self::Unreadable(problem.to_owned())
    }
}

fn contain_panics<T>(read: impl FnOnce() -> Result<T, ParquetError>) -> Result<T, TableError> {
    match panic::catch_unwind(AssertUnwindSafe(read)) {
        Ok(result) => Ok(result?),
        Err(_) => Err(TableError::damaged("its parts contradict each other")),
    }
}

fn came_from_the_system(error: &io::Error) -> bool {
    error.raw_os_error().is_some() && error.kind() != io::ErrorKind::InvalidInput
}

#[derive(Debug)]
struct Leaf {
    index: usize,
    max_level: i16,
    decoder: Decoder,
}

#[derive(Debug)]
pub struct Field {
    pub name: String,
    pub stored: StoredType,
    pub scale: Option<u32>,
    leaf: Option<Leaf>,
}

impl Field {
    pub fn is_readable(&self) -> bool {
        self.leaf.is_some()
    }
}

#[derive(Debug, Default)]
pub struct Batch {
    pub first_row: u64,
    pub rows: usize,
    pub columns: Vec<Vec<Cell>>,
}

pub struct Table {
    reader: SerializedFileReader<File>,
    fields: Vec<Field>,
}

impl Table {
    pub fn open(file: File) -> Result<Self, TableError> {
        let reader = contain_panics(|| SerializedFileReader::new(file))?;
        let schema = reader.metadata().file_metadata().schema_descr();
        let mut fields: Vec<Field> = schema
            .root_schema()
            .get_fields()
            .iter()
            .map(|field| Field {
                name: field.name().to_owned(),
                stored: StoredType::Nested,
                scale: None,
                leaf: None,
            })
            .collect();
        for (index, column) in schema.columns().iter().enumerate() {
            let is_flat = column.path().parts().len() == 1 && column.max_rep_level() == 0;
            if let Some(field) = fields.get_mut(schema.get_column_root_idx(index))
                && is_flat
            {
                let (stored, decoder) = classify(column);
                field.stored = stored;
                field.scale = match decoder {
                    Some(Decoder::Decimal { scale }) => Some(scale),
                    _ => None,
                };
                field.leaf = decoder.map(|decoder| Leaf {
                    index,
                    max_level: column.max_def_level(),
                    decoder,
                });
            }
        }
        Ok(Self { reader, fields })
    }

    pub fn fields(&self) -> &[Field] {
        &self.fields
    }

    pub fn read(&self, fields: &[usize], mut visit: impl FnMut(&Batch)) -> Result<(), TableError> {
        let leaves: Vec<&Leaf> = fields
            .iter()
            .filter_map(|&field| self.fields[field].leaf.as_ref())
            .collect();
        let mut batch = Batch {
            first_row: 1,
            rows: 0,
            columns: vec![Vec::with_capacity(ROWS_PER_BATCH); leaves.len()],
        };
        for index in 0..self.reader.num_row_groups() {
            let group = contain_panics(|| self.reader.get_row_group(index))?;
            read_row_group(group.as_ref(), &leaves, &mut batch, &mut visit)?;
        }
        Ok(())
    }
}

fn read_row_group(
    group: &dyn RowGroupReader,
    leaves: &[&Leaf],
    batch: &mut Batch,
    visit: &mut impl FnMut(&Batch),
) -> Result<(), TableError> {
    let mut readers = contain_panics(|| {
        let readers = leaves
            .iter()
            .map(|leaf| group.get_column_reader(leaf.index));
        readers.collect::<Result<Vec<_>, _>>()
    })?;
    let mut left = usize::try_from(group.metadata().num_rows())
        .map_err(|_| TableError::damaged("a row group has a negative row count"))?;
    let mut levels = Vec::with_capacity(ROWS_PER_BATCH);
    while left > 0 {
        batch.rows = left.min(ROWS_PER_BATCH);
        for ((leaf, reader), cells) in leaves.iter().zip(&mut readers).zip(&mut batch.columns) {
            cells.clear();
            contain_panics(|| leaf.read(reader, batch.rows, &mut levels, cells))?;
            if cells.len() != batch.rows {
                return Err(TableError::damaged(
                    "a column has fewer rows than the others",
                ));
            }
        }
        visit(batch);
        batch.first_row += batch.rows as u64;
        left -= batch.rows;
    }
    Ok(())
}

impl Leaf {
    fn read(
        &self,
        reader: &mut ColumnReader,
        rows: usize,
        levels: &mut Vec<i16>,
        cells: &mut Vec<Cell>,
    ) -> Result<(), ParquetError> {
        let decoder = self.decoder;
        let mut drain = Drain {
            rows,
            max_level: self.max_level,
            levels,
            cells,
        };
        match reader {
            ColumnReader::BoolColumnReader(reader) => drain.read(reader, Cell::Boolean),
            ColumnReader::Int32ColumnReader(reader) => {
                drain.read(reader, |value| decoder.integer(value.into()))
            }
            ColumnReader::Int64ColumnReader(reader) => {
                drain.read(reader, |value| decoder.integer(value))
            }
            ColumnReader::Int96ColumnReader(reader) => drain.read(reader, legacy_timestamp),
            ColumnReader::FloatColumnReader(reader) => drain.read(reader, |value| {
                Cell::floating_point(value.is_finite(), &value.to_string())
            }),
            ColumnReader::DoubleColumnReader(reader) => drain.read(reader, |value| {
                Cell::floating_point(value.is_finite(), &value.to_string())
            }),
            ColumnReader::ByteArrayColumnReader(reader) => {
                drain.read(reader, |value| decoder.bytes(value))
            }
            ColumnReader::FixedLenByteArrayColumnReader(reader) => {
                drain.read(reader, |value| decoder.bytes(value.into()))
            }
        }
    }
}

struct Drain<'a> {
    rows: usize,
    max_level: i16,
    levels: &'a mut Vec<i16>,
    cells: &'a mut Vec<Cell>,
}

impl Drain<'_> {
    fn read<T: DataType>(
        &mut self,
        reader: &mut ColumnReaderImpl<T>,
        decode: impl FnMut(T::T) -> Cell,
    ) -> Result<(), ParquetError> {
        self.levels.clear();
        let mut values = Vec::with_capacity(self.rows);
        reader.read_records(self.rows, Some(self.levels), None, &mut values)?;
        let mut values = values.into_iter().map(decode);
        if self.max_level == 0 {
            self.cells.extend(values);
            return Ok(());
        }
        for &level in &*self.levels {
            self.cells.push(if level == self.max_level {
                values.next().ok_or_else(|| {
                    ParquetError::General("a column has fewer values than it declares".to_owned())
                })?
            } else {
                Cell::Empty
            });
        }
        Ok(())
    }
}
