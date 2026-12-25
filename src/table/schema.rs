use std::fmt;

use parquet::basic::{ConvertedType, LogicalType, TimeUnit, Type as PhysicalType};
use parquet::schema::types::ColumnDescriptor;

use super::cell::{Decoder, NANOSECONDS};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredType {
    Text,
    WholeNumber,
    Decimal,
    FloatingPoint,
    Boolean,
    Date,
    Datetime,
    Nothing,
    Nested,
    Other(String),
}

impl fmt::Display for StoredType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Text => "text",
            Self::WholeNumber => "whole numbers",
            Self::Decimal => "decimal numbers",
            Self::FloatingPoint => "floating point numbers",
            Self::Boolean => "true or false",
            Self::Date => "dates",
            Self::Datetime => "dates with a time",
            Self::Nothing => "no values",
            Self::Nested => "nested values",
            Self::Other(name) => return write!(formatter, "{name} values"),
        })
    }
}

pub fn classify(column: &ColumnDescriptor) -> (StoredType, Option<Decoder>) {
    let (stored, decoder) = match column.logical_type_ref() {
        Some(logical) => classify_logical(logical, column),
        None => classify_converted(column),
    };
    let decoder = decoder.filter(|decoder| decoder.can_read(column.physical_type()));
    match (stored, &decoder) {
        (stored @ StoredType::Other(_), _) | (stored, Some(_)) => (stored, decoder),
        (_, None) => (other_type(column), None),
    }
}

fn classify_logical(
    logical: &LogicalType,
    column: &ColumnDescriptor,
) -> (StoredType, Option<Decoder>) {
    match logical {
        LogicalType::String | LogicalType::Enum | LogicalType::Json => {
            (StoredType::Text, Some(Decoder::Text))
        }
        LogicalType::Decimal(decimal) => classify_decimal(decimal.scale),
        LogicalType::Integer(integer) => {
            let decoder = match (integer.is_signed, integer.bit_width) {
                (true, _) => Decoder::Signed,
                (false, 64) => Decoder::Unsigned64,
                (false, _) => Decoder::Unsigned32,
            };
            (StoredType::WholeNumber, Some(decoder))
        }
        LogicalType::Date => (StoredType::Date, Some(Decoder::Date)),
        LogicalType::Timestamp(timestamp) => {
            let units_per_second = match timestamp.unit {
                TimeUnit::MILLIS => 1_000,
                TimeUnit::MICROS => 1_000_000,
                TimeUnit::NANOS => NANOSECONDS,
            };
            classify_timestamp(units_per_second)
        }
        LogicalType::Unknown => (StoredType::Nothing, Some(Decoder::Nothing)),
        LogicalType::Time(_) => (StoredType::Other("time of day".to_owned()), None),
        LogicalType::Uuid => (StoredType::Other("UUID".to_owned()), None),
        _ => (other_type(column), None),
    }
}

fn classify_converted(column: &ColumnDescriptor) -> (StoredType, Option<Decoder>) {
    match column.converted_type() {
        ConvertedType::NONE => classify_physical(column),
        ConvertedType::UTF8 | ConvertedType::ENUM | ConvertedType::JSON => {
            (StoredType::Text, Some(Decoder::Text))
        }
        ConvertedType::DECIMAL => classify_decimal(column.type_scale()),
        ConvertedType::DATE => (StoredType::Date, Some(Decoder::Date)),
        ConvertedType::TIMESTAMP_MILLIS => classify_timestamp(1_000),
        ConvertedType::TIMESTAMP_MICROS => classify_timestamp(1_000_000),
        ConvertedType::UINT_8 | ConvertedType::UINT_16 | ConvertedType::UINT_32 => {
            (StoredType::WholeNumber, Some(Decoder::Unsigned32))
        }
        ConvertedType::UINT_64 => (StoredType::WholeNumber, Some(Decoder::Unsigned64)),
        ConvertedType::INT_8
        | ConvertedType::INT_16
        | ConvertedType::INT_32
        | ConvertedType::INT_64 => (StoredType::WholeNumber, Some(Decoder::Signed)),
        ConvertedType::TIME_MILLIS | ConvertedType::TIME_MICROS => {
            (StoredType::Other("time of day".to_owned()), None)
        }
        _ => (other_type(column), None),
    }
}

fn classify_physical(column: &ColumnDescriptor) -> (StoredType, Option<Decoder>) {
    match column.physical_type() {
        PhysicalType::BOOLEAN => (StoredType::Boolean, Some(Decoder::Boolean)),
        PhysicalType::INT32 | PhysicalType::INT64 => {
            (StoredType::WholeNumber, Some(Decoder::Signed))
        }
        PhysicalType::INT96 => (StoredType::Datetime, Some(Decoder::LegacyTimestamp)),
        PhysicalType::FLOAT | PhysicalType::DOUBLE => {
            (StoredType::FloatingPoint, Some(Decoder::FloatingPoint))
        }
        PhysicalType::BYTE_ARRAY => (StoredType::Text, Some(Decoder::Text)),
        PhysicalType::FIXED_LEN_BYTE_ARRAY => (other_type(column), None),
    }
}

fn classify_decimal(scale: i32) -> (StoredType, Option<Decoder>) {
    match u32::try_from(scale) {
        Ok(0) => (StoredType::WholeNumber, Some(Decoder::Decimal { scale: 0 })),
        Ok(scale) => (StoredType::Decimal, Some(Decoder::Decimal { scale })),
        Err(_) => (StoredType::Other("negative scale".to_owned()), None),
    }
}

fn classify_timestamp(units_per_second: i64) -> (StoredType, Option<Decoder>) {
    (
        StoredType::Datetime,
        Some(Decoder::Timestamp { units_per_second }),
    )
}

fn other_type(column: &ColumnDescriptor) -> StoredType {
    let name = match (column.logical_type_ref(), column.converted_type()) {
        (Some(logical), _) => format!("{logical:?}"),
        (None, ConvertedType::NONE) => column.physical_type().to_string(),
        (None, converted) => converted.to_string(),
    };
    StoredType::Other(name)
}
