use std::borrow::Cow;

use parquet::basic::Type as PhysicalType;
use parquet::data_type::{ByteArray, Int96};

use crate::date::{DateError, Moment};
use crate::encoding::read_utf8;
use crate::number::{Decimal, NumberError, NumberFormat};
use crate::row::Value;
use crate::rules::Violation;

pub const NANOSECONDS: i64 = 1_000_000_000;
const JULIAN_DAY_OF_UNIX_EPOCH: i64 = 2_440_588;
const SECONDS_IN_A_DAY: i64 = 86_400;

#[derive(Debug, Clone)]
pub enum Cell {
    Empty,
    Text(ByteArray),
    Boolean(bool),
    Number(Decimal),
    Date(Moment),
    Datetime(Moment),
    Refused { shown: String, reason: Violation },
}

impl Cell {
    pub fn value(&self) -> Result<Option<Value<'_>>, Violation> {
        match self {
            Self::Empty => Ok(None),
            Self::Text(bytes) => read_utf8(bytes.data())
                .map(|text| Some(Value::Text(text)))
                .map_err(Violation::Undecodable),
            Self::Boolean(flag) => Ok(Some(Value::Text(boolean_text(*flag)))),
            Self::Number(number) => Ok(Some(Value::Number(number.without_trailing_zeros()))),
            Self::Date(moment) | Self::Datetime(moment) => Ok(Some(Value::Moment(*moment))),
            Self::Refused { reason, .. } => Err(*reason),
        }
    }

    pub fn shown(&self) -> Cow<'_, str> {
        match self {
            Self::Empty => "".into(),
            Self::Text(bytes) => String::from_utf8_lossy(bytes.data()),
            Self::Boolean(flag) => boolean_text(*flag).into(),
            Self::Number(number) => number.to_string().into(),
            Self::Date(moment) => moment.iso_date_text().into(),
            Self::Datetime(moment) => moment.iso_datetime_text().into(),
            Self::Refused { shown, .. } => shown.into(),
        }
    }

    fn number(units: Option<i128>, scale: u32) -> Self {
        match units.and_then(|units| Decimal::from_units(units, scale)) {
            Some(number) => Self::Number(number),
            None => Self::Refused {
                shown: String::new(),
                reason: Violation::NotANumber(NumberError::TooManyDigits),
            },
        }
    }

    pub fn floating_point(finite: bool, shortest: &str) -> Self {
        let refused = |reason| Self::Refused {
            shown: shortest.to_owned(),
            reason: Violation::NotANumber(reason),
        };
        if !finite {
            return refused(NumberError::NotFinite);
        }
        match NumberFormat::PLAIN.parse(shortest) {
            Ok(number) => Self::Number(number),
            Err(error) => refused(error),
        }
    }

    fn moment(moment: Option<Moment>, wrap: fn(Moment) -> Self) -> Self {
        moment.map_or_else(
            || Self::Refused {
                shown: String::new(),
                reason: Violation::NotADate(DateError::Year),
            },
            wrap,
        )
    }
}

fn boolean_text(flag: bool) -> &'static str {
    if flag { "true" } else { "false" }
}

#[derive(Debug, Clone, Copy)]
pub enum Decoder {
    Text,
    Boolean,
    Signed,
    Unsigned32,
    Unsigned64,
    Decimal { scale: u32 },
    FloatingPoint,
    Date,
    Timestamp { units_per_second: i64 },
    LegacyTimestamp,
    Nothing,
}

impl Decoder {
    pub fn integer(self, value: i64) -> Cell {
        match self {
            Self::Unsigned32 => Cell::number(Some((value & i64::from(u32::MAX)).into()), 0),
            Self::Unsigned64 => Cell::number(Some(value.cast_unsigned().into()), 0),
            Self::Decimal { scale } => Cell::number(Some(value.into()), scale),
            Self::Date => Cell::moment(Moment::from_unix_days(value), Cell::Date),
            Self::Timestamp { units_per_second } => {
                let fraction =
                    value.rem_euclid(units_per_second) * (NANOSECONDS / units_per_second);
                let seconds = value.div_euclid(units_per_second);
                Cell::moment(
                    Moment::from_unix_time(seconds, fraction as u32),
                    Cell::Datetime,
                )
            }
            Self::Nothing => Cell::Empty,
            _ => Cell::number(Some(value.into()), 0),
        }
    }

    pub fn bytes(self, value: ByteArray) -> Cell {
        match self {
            Self::Decimal { scale } => Cell::number(signed_big_endian(value.data()), scale),
            Self::Nothing => Cell::Empty,
            _ => Cell::Text(value),
        }
    }

    pub fn can_read(self, physical: PhysicalType) -> bool {
        use PhysicalType::{
            BOOLEAN, BYTE_ARRAY, DOUBLE, FIXED_LEN_BYTE_ARRAY, FLOAT, INT32, INT64, INT96,
        };
        match self {
            Self::Text => physical == BYTE_ARRAY,
            Self::Boolean => physical == BOOLEAN,
            Self::Signed => matches!(physical, INT32 | INT64),
            Self::Unsigned32 | Self::Date => physical == INT32,
            Self::Unsigned64 | Self::Timestamp { .. } => physical == INT64,
            Self::Decimal { .. } => {
                matches!(physical, INT32 | INT64 | BYTE_ARRAY | FIXED_LEN_BYTE_ARRAY)
            }
            Self::FloatingPoint => matches!(physical, FLOAT | DOUBLE),
            Self::LegacyTimestamp => physical == INT96,
            Self::Nothing => true,
        }
    }
}

pub fn legacy_timestamp(value: Int96) -> Cell {
    let &[low, high, day] = value.data() else {
        return Cell::Empty;
    };
    let nanoseconds = i64::from(high) << 32 | i64::from(low);
    let days = i64::from(day) - JULIAN_DAY_OF_UNIX_EPOCH;
    let seconds = days * SECONDS_IN_A_DAY + nanoseconds.div_euclid(NANOSECONDS);
    Cell::moment(
        Moment::from_unix_time(seconds, nanoseconds.rem_euclid(NANOSECONDS) as u32),
        Cell::Datetime,
    )
}

fn signed_big_endian(bytes: &[u8]) -> Option<i128> {
    const WIDTH: usize = size_of::<i128>();
    let negative = bytes.first().is_some_and(|first| *first >= 0x80);
    let filler = if negative { 0xFF } else { 0 };
    let (extra, tail) = bytes.split_at(bytes.len().saturating_sub(WIDTH));
    if extra.iter().any(|byte| *byte != filler) {
        return None;
    }
    let mut buffer = [filler; WIDTH];
    buffer[WIDTH - tail.len()..].copy_from_slice(tail);
    let units = i128::from_be_bytes(buffer);
    (units.is_negative() == negative).then_some(units)
}
