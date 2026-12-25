use std::iter;

use crate::date::{DatePattern, Moment};
use crate::number::{Decimal, NumberFormat};

use super::csv_column::CsvColumn;

pub const NUMBER_FORMATS: [NumberFormat; 6] = [
    number_format('.', None),
    number_format(',', None),
    number_format('.', Some(',')),
    number_format(',', Some('.')),
    number_format('.', Some(' ')),
    number_format(',', Some(' ')),
];

const COMPACT_DATE: &str = "YYYYMMDD";
const DATES: [(&str, StartsWith); 8] = [
    ("YYYY-MM-DD", StartsWith::Year),
    ("YYYY/MM/DD", StartsWith::Year),
    ("DD/MM/YYYY", StartsWith::Day),
    ("MM/DD/YYYY", StartsWith::Month),
    ("DD-MM-YYYY", StartsWith::Day),
    ("MM-DD-YYYY", StartsWith::Month),
    ("DD.MM.YYYY", StartsWith::Day),
    (COMPACT_DATE, StartsWith::Year),
];
const TIMES: [&str; 4] = [" hh:mm:ss", " hh:mm", "Thh:mm:ss", "Thh:mm"];

const fn number_format(decimal: char, thousands: Option<char>) -> NumberFormat {
    NumberFormat { decimal, thousands }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartsWith {
    Year,
    Day,
    Month,
}

#[derive(Debug)]
pub struct DateLayout {
    pub pattern: DatePattern,
    pub order: StartsWith,
    pub has_time: bool,
    is_compact: bool,
}

impl DateLayout {
    pub fn all() -> Vec<Self> {
        let layouts = DATES.into_iter().flat_map(|(date, order)| {
            let is_compact = date == COMPACT_DATE;
            let times = TIMES.into_iter().filter(move |_| !is_compact);
            let with_time = times.map(move |time| format!("{date}{time}"));
            iter::once((DatePattern::date(date), false))
                .chain(with_time.map(|layout| (DatePattern::datetime(&layout), true)))
                .filter_map(move |(pattern, has_time)| {
                    Some(Self {
                        pattern: pattern.ok()?,
                        order,
                        has_time,
                        is_compact,
                    })
                })
        });
        layouts.collect()
    }

    pub fn read(&self, text: &str) -> Option<Moment> {
        let moment = self.pattern.read(text).ok()?;
        let is_plausible = !self.is_compact || (1900..=2100).contains(&moment.year);
        is_plausible.then_some(moment)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherReading {
    pub text: String,
    pub chosen: Decimal,
    pub other: Decimal,
}

#[derive(Debug)]
pub struct Notation {
    pub numbers: usize,
    pub other_reading: Option<OtherReading>,
    pub preferred_order: Option<StartsWith>,
}

impl Notation {
    pub fn resolve(columns: &[CsvColumn], layouts: &[DateLayout], delimiter: u8) -> Self {
        let numbers = best_number_format(columns, delimiter);
        Self {
            numbers,
            other_reading: other_reading(columns, numbers),
            preferred_order: preferred_order(columns, layouts),
        }
    }
}

fn best_number_format(columns: &[CsvColumn], delimiter: u8) -> usize {
    let mut best = (0, 0);
    let clashes = |format: &NumberFormat| format.decimal == char::from(delimiter);
    let indexed = || NUMBER_FORMATS.iter().enumerate();
    let likely = indexed().filter(|(_, format)| !clashes(format));
    let unlikely = indexed().filter(|(_, format)| clashes(format));
    for (index, _) in likely.chain(unlikely) {
        let readable = columns_read_by(columns, index).count();
        if readable > best.0 {
            best = (readable, index);
        }
    }
    best.1
}

fn columns_read_by(columns: &[CsvColumn], format: usize) -> impl Iterator<Item = &CsvColumn> {
    columns
        .iter()
        .filter(move |column| column.numbers_in(format).is_some())
}

fn other_reading(columns: &[CsvColumn], chosen: usize) -> Option<OtherReading> {
    let readable = columns_read_by(columns, chosen).count();
    let text = columns_read_by(columns, chosen).find_map(CsvColumn::separated_number)?;
    let value = NUMBER_FORMATS[chosen].parse(text).ok()?;
    (0..NUMBER_FORMATS.len())
        .filter(|&other| columns_read_by(columns, other).count() == readable)
        .filter_map(|other| NUMBER_FORMATS[other].parse(text).ok())
        .find(|other| *other != value)
        .map(|other| OtherReading {
            text: text.to_owned(),
            chosen: value,
            other,
        })
}

fn preferred_order(columns: &[CsvColumn], layouts: &[DateLayout]) -> Option<StartsWith> {
    let is_certain = |order| {
        columns.iter().any(|column| {
            let mut orders = column.date_layouts().map(|layout| layouts[layout].order);
            orders.next() == Some(order) && orders.next().is_none()
        })
    };
    match (is_certain(StartsWith::Day), is_certain(StartsWith::Month)) {
        (true, false) => Some(StartsWith::Day),
        (false, true) => Some(StartsWith::Month),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_its_own_layouts() {
        let layouts = DateLayout::all();
        assert_eq!(layouts.len(), 7 * 5 + 1);
        let readers = |text| {
            let reads = layouts.iter().filter(|layout| layout.read(text).is_some());
            reads
                .map(|layout| layout.pattern.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(readers("05/03/2026"), ["DD/MM/YYYY", "MM/DD/YYYY"]);
        assert_eq!(readers("25/03/2026 10:00"), ["DD/MM/YYYY hh:mm"]);
        assert_eq!(readers("20260305"), ["YYYYMMDD"]);
        assert_eq!(readers("12340305"), [""; 0]);
    }
}
