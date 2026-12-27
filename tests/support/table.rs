#![allow(dead_code)]

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parquet::data_type::{ByteArray, ByteArrayType, DataType, DoubleType, Int32Type, Int64Type};
use parquet::file::properties::WriterProperties;
use parquet::file::writer::{SerializedColumnWriter, SerializedFileWriter};
use parquet::schema::parser::parse_message_type;

pub enum Values {
    Text(Vec<Option<String>>),
    Whole(Vec<Option<i64>>),
    Cents(Vec<Option<i64>>),
    Days(Vec<Option<i32>>),
    Floating(Vec<Option<f64>>),
}

impl Values {
    fn schema_type(&self) -> (&'static str, &'static str) {
        match self {
            Self::Text(_) => ("binary", "(UTF8)"),
            Self::Whole(_) => ("int64", ""),
            Self::Cents(_) => ("int64", "(DECIMAL(18,2))"),
            Self::Days(_) => ("int32", "(DATE)"),
            Self::Floating(_) => ("double", ""),
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::Text(values) => values.len(),
            Self::Whole(values) | Self::Cents(values) => values.len(),
            Self::Days(values) => values.len(),
            Self::Floating(values) => values.len(),
        }
    }

    fn write(&self, writer: &mut SerializedColumnWriter<'_>, rows: std::ops::Range<usize>) {
        match self {
            Self::Text(values) => write_column::<ByteArrayType, _>(writer, &values[rows], |text| {
                ByteArray::from(text.as_str())
            }),
            Self::Whole(values) | Self::Cents(values) => {
                write_column::<Int64Type, _>(writer, &values[rows], |value| *value);
            }
            Self::Days(values) => {
                write_column::<Int32Type, _>(writer, &values[rows], |value| *value);
            }
            Self::Floating(values) => {
                write_column::<DoubleType, _>(writer, &values[rows], |value| *value);
            }
        }
    }
}

fn write_column<T: DataType, V>(
    writer: &mut SerializedColumnWriter<'_>,
    cells: &[Option<V>],
    convert: impl Fn(&V) -> T::T,
) {
    let present: Vec<T::T> = cells.iter().flatten().map(convert).collect();
    let levels: Vec<i16> = cells.iter().map(|cell| cell.is_some().into()).collect();
    writer
        .typed::<T>()
        .write_batch(&present, Some(&levels), None)
        .unwrap();
}

pub fn write_parquet(name: &str, columns: &[(&str, Values)], rows_per_group: usize) -> PathBuf {
    let fields: String = columns
        .iter()
        .map(|(name, values)| {
            let (physical, logical) = values.schema_type();
            format!("optional {physical} {name} {logical};\n")
        })
        .collect();
    let schema = parse_message_type(&format!("message table {{ {fields} }}")).unwrap();
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let properties = WriterProperties::builder()
        .set_data_page_row_count_limit(100)
        .set_write_batch_size(50)
        .build();
    let file = File::create(&path).unwrap();
    let mut writer =
        SerializedFileWriter::new(file, Arc::new(schema), Arc::new(properties)).unwrap();
    let rows = columns[0].1.len();
    for start in (0..rows).step_by(rows_per_group) {
        let mut group = writer.next_row_group().unwrap();
        for (_, values) in columns {
            let mut column = group.next_column().unwrap().unwrap();
            values.write(&mut column, start..rows.min(start + rows_per_group));
            column.close().unwrap();
        }
        group.close().unwrap();
    }
    writer.close().unwrap();
    path
}
