use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Moment {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub nanosecond: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Year,
    Month,
    Day,
    Hour,
    Minute,
    Second,
    Literal(char),
}

impl Part {
    const NUMERIC: [(Self, &'static str); 6] = [
        (Self::Year, "YYYY"),
        (Self::Month, "MM"),
        (Self::Day, "DD"),
        (Self::Hour, "hh"),
        (Self::Minute, "mm"),
        (Self::Second, "ss"),
    ];
}

const LAST_YEAR: u16 = 9_999;
const DAYS_IN_400_YEARS: i64 = 146_097;
const SECONDS_IN_A_DAY: i64 = 86_400;
const UNIX_EPOCH: Moment = Moment {
    year: 1970,
    month: 1,
    day: 1,
    hour: 0,
    minute: 0,
    second: 0,
    nanosecond: 0,
};

const ISO_DATE: [Part; 5] = [
    Part::Year,
    Part::Literal('-'),
    Part::Month,
    Part::Literal('-'),
    Part::Day,
];

const ISO_DATETIME: [Part; 11] = [
    Part::Year,
    Part::Literal('-'),
    Part::Month,
    Part::Literal('-'),
    Part::Day,
    Part::Literal('T'),
    Part::Hour,
    Part::Literal(':'),
    Part::Minute,
    Part::Literal(':'),
    Part::Second,
];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PatternError {
    #[error("`{0}` is not a date part; use YYYY, MM, DD, hh, mm and ss")]
    UnknownPart(String),
    #[error("`{0}` appears more than once")]
    Repeated(&'static str),
    #[error("`{0}` is missing")]
    Missing(&'static str),
    #[error("`{0}` is a time of day; use type = \"datetime\"")]
    TimeInDate(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DateError {
    #[error("does not follow the declared layout")]
    Layout,
    #[error("month {month} does not exist{}", swapped_hint(*.swapped))]
    Month { month: u8, swapped: bool },
    #[error("day {day} does not exist in month {month} of {year}")]
    Day { year: u16, month: u8, day: u8 },
    #[error("time of day does not exist")]
    Time,
    #[error("the year is not between 0 and {LAST_YEAR}")]
    Year,
}

fn swapped_hint(swapped: bool) -> &'static str {
    if swapped {
        ", day and month look swapped"
    } else {
        ""
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatePattern {
    source: String,
    parts: Vec<Part>,
}

impl fmt::Display for DatePattern {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.source)
    }
}

impl DatePattern {
    pub fn date(source: &str) -> Result<Self, PatternError> {
        let pattern = Self::parse(source)?;
        pattern.require(&["YYYY", "MM", "DD"])?;
        let time_part = pattern
            .names()
            .find(|name| ["hh", "mm", "ss"].contains(name));
        match time_part {
            Some(name) => Err(PatternError::TimeInDate(name)),
            None => Ok(pattern),
        }
    }

    pub fn datetime(source: &str) -> Result<Self, PatternError> {
        let pattern = Self::parse(source)?;
        pattern.require(&["YYYY", "MM", "DD", "hh", "mm"])?;
        Ok(pattern)
    }

    fn parse(source: &str) -> Result<Self, PatternError> {
        let mut parts = Vec::new();
        let mut rest = source;
        while let Some(first) = rest.chars().next() {
            let known = Part::NUMERIC
                .into_iter()
                .find(|(_, name)| rest.starts_with(name));
            let length = if let Some((part, name)) = known {
                if parts.contains(&part) {
                    return Err(PatternError::Repeated(name));
                }
                parts.push(part);
                name.len()
            } else if first == 'T' || !first.is_alphanumeric() {
                parts.push(Part::Literal(first));
                first.len_utf8()
            } else {
                let run = rest.chars().take_while(|next| *next == first).collect();
                return Err(PatternError::UnknownPart(run));
            };
            rest = &rest[length..];
        }
        Ok(Self {
            source: source.to_owned(),
            parts,
        })
    }

    fn names(&self) -> impl Iterator<Item = &'static str> {
        self.parts.iter().filter_map(|part| {
            Part::NUMERIC
                .into_iter()
                .find_map(|(numeric, name)| (numeric == *part).then_some(name))
        })
    }

    fn require(&self, names: &[&'static str]) -> Result<(), PatternError> {
        for &name in names {
            if !self.names().any(|present| present == name) {
                return Err(PatternError::Missing(name));
            }
        }
        Ok(())
    }

    pub fn read(&self, text: &str) -> Result<Moment, DateError> {
        read_parts(&self.parts, text)
    }
}

fn read_parts(parts: &[Part], text: &str) -> Result<Moment, DateError> {
    let mut moment = Moment::default();
    let mut rest = text;
    for part in parts {
        match part {
            Part::Literal(expected) => {
                rest = rest.strip_prefix(*expected).ok_or(DateError::Layout)?;
            }
            Part::Year => moment.year = take_number(&mut rest, 4)?,
            Part::Month => moment.month = take_pair(&mut rest)?,
            Part::Day => moment.day = take_pair(&mut rest)?,
            Part::Hour => moment.hour = take_pair(&mut rest)?,
            Part::Minute => moment.minute = take_pair(&mut rest)?,
            Part::Second => moment.second = take_pair(&mut rest)?,
        }
    }
    if !rest.is_empty() {
        return Err(DateError::Layout);
    }
    moment.validate()
}

impl Moment {
    pub fn iso_date(text: &str) -> Result<Self, DateError> {
        read_parts(&ISO_DATE, text)
    }

    pub fn iso_datetime(text: &str) -> Result<Self, DateError> {
        read_parts(&ISO_DATETIME, text)
    }

    pub fn date(self) -> Self {
        Self {
            hour: 0,
            minute: 0,
            second: 0,
            nanosecond: 0,
            ..self
        }
    }

    pub fn from_unix_days(days: i64) -> Option<Self> {
        Self::from_day_number(days.checked_add(UNIX_EPOCH.day_number())?)
    }

    pub fn from_unix_time(seconds: i64, nanosecond: u32) -> Option<Self> {
        let date = Self::from_unix_days(seconds.div_euclid(SECONDS_IN_A_DAY))?;
        let time = seconds.rem_euclid(SECONDS_IN_A_DAY);
        Some(Self {
            hour: (time / 3_600) as u8,
            minute: (time / 60 % 60) as u8,
            second: (time % 60) as u8,
            nanosecond,
            ..date
        })
    }

    fn from_day_number(number: i64) -> Option<Self> {
        let new_year = |year| Self { year, ..UNIX_EPOCH };
        let first = new_year(0).day_number();
        let guess = number.checked_sub(first)?.checked_mul(400)? / DAYS_IN_400_YEARS;
        let mut year = u16::try_from(guess)
            .ok()
            .filter(|year| number >= first && *year <= LAST_YEAR + 1)?;
        if new_year(year).day_number() > number {
            year -= 1;
        } else if new_year(year + 1).day_number() <= number {
            year += 1;
        }
        if year > LAST_YEAR {
            return None;
        }
        let mut day = number - new_year(year).day_number() + 1;
        let mut month = 1;
        while day > days_in_month(year, month).into() {
            day -= i64::from(days_in_month(year, month));
            month += 1;
        }
        Some(Self {
            year,
            month,
            day: day as u8,
            ..Self::default()
        })
    }

    pub fn iso_date_text(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    pub fn iso_datetime_text(&self) -> String {
        let date = self.iso_date_text();
        let mut text = format!(
            "{date}T{:02}:{:02}:{:02}",
            self.hour, self.minute, self.second
        );
        if self.nanosecond > 0 {
            let fraction = format!(".{:09}", self.nanosecond);
            text.push_str(fraction.trim_end_matches('0'));
        }
        text
    }

    pub fn day_number(self) -> i64 {
        let years = i64::from(self.year);
        let leap_days = leap_years_before(self.year);
        let months: i64 = (1..self.month)
            .map(|month| i64::from(days_in_month(self.year, month)))
            .sum();
        years * 365 + leap_days + months + i64::from(self.day)
    }

    fn validate(self) -> Result<Self, DateError> {
        let Self {
            year, month, day, ..
        } = self;
        if !(1..=12).contains(&month) {
            return Err(DateError::Month {
                month,
                swapped: (1..=12).contains(&day) && (13..=31).contains(&month),
            });
        }
        if !(1..=days_in_month(year, month)).contains(&day) {
            return Err(DateError::Day { year, month, day });
        }
        if self.hour > 23 || self.minute > 59 || self.second > 59 {
            return Err(DateError::Time);
        }
        Ok(self)
    }
}

fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn is_leap(year: u16) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

fn leap_years_before(year: u16) -> i64 {
    let multiples = |step: u16| i64::from(year.div_ceil(step));
    multiples(4) - multiples(100) + multiples(400)
}

fn take_number(rest: &mut &str, length: usize) -> Result<u16, DateError> {
    let (digits, tail) = rest.split_at_checked(length).ok_or(DateError::Layout)?;
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(DateError::Layout);
    }
    *rest = tail;
    digits.parse().map_err(|_| DateError::Layout)
}

fn take_pair(rest: &mut &str) -> Result<u8, DateError> {
    take_number(rest, 2).and_then(|number| u8::try_from(number).map_err(|_| DateError::Layout))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moment(year: u16, month: u8, day: u8) -> Moment {
        Moment {
            year,
            month,
            day,
            ..Moment::default()
        }
    }

    #[test]
    fn reads_dates_in_the_declared_order() {
        for (pattern, text) in [
            ("DD/MM/YYYY", "05/03/2026"),
            ("YYYY-MM-DD", "2026-03-05"),
            ("MM.DD.YYYY", "03.05.2026"),
            ("YYYYMMDD", "20260305"),
        ] {
            let pattern = DatePattern::date(pattern).unwrap();
            assert_eq!(pattern.read(text), Ok(moment(2026, 3, 5)), "{text}");
        }
    }

    #[test]
    fn reads_the_time_of_day() {
        let pattern = DatePattern::datetime("YYYY-MM-DDThh:mm:ss").unwrap();
        let expected = Moment {
            hour: 23,
            minute: 59,
            second: 7,
            ..moment(2026, 12, 31)
        };
        assert_eq!(pattern.read("2026-12-31T23:59:07"), Ok(expected));
        assert_eq!(pattern.read("2026-12-31T24:00:00"), Err(DateError::Time));
        assert_eq!(pattern.read("2026-12-31 23:59:07"), Err(DateError::Layout));
    }

    #[test]
    fn refuses_anything_that_is_not_the_exact_layout() {
        let pattern = DatePattern::date("DD/MM/YYYY").unwrap();
        for text in [
            "",
            "5/3/2026",
            "05/03/26",
            "05-03-2026",
            "05/03/2026 ",
            "05/03/2026 10:00",
            "+5/03/2026",
            "\u{661}\u{662}/03/2026",
        ] {
            assert_eq!(pattern.read(text), Err(DateError::Layout), "{text:?}");
        }
    }

    #[test]
    fn follows_the_calendar() {
        let pattern = DatePattern::date("DD/MM/YYYY").unwrap();
        for text in ["29/02/2024", "29/02/2000", "31/12/2026"] {
            assert!(pattern.read(text).is_ok(), "{text}");
        }
        for text in ["29/02/2026", "29/02/1900", "31/04/2026", "00/01/2026"] {
            assert!(
                matches!(pattern.read(text), Err(DateError::Day { .. })),
                "{text}"
            );
        }
    }

    #[test]
    fn numbers_days_without_gaps() {
        let mut expected = moment(0, 1, 1).day_number();
        for year in 0..=2_401 {
            for month in 1..=12 {
                for day in 1..=days_in_month(year, month) {
                    assert_eq!(moment(year, month, day).day_number(), expected);
                    expected += 1;
                }
            }
        }
        assert_eq!(UNIX_EPOCH.day_number(), 719_529);
        let days = moment(2026, 12, 24).day_number() - moment(2024, 2, 28).day_number();
        assert_eq!(days, 1_030);
    }

    #[test]
    fn turns_every_day_number_back_into_its_date() {
        let first = moment(0, 1, 1).day_number();
        let last = moment(9_999, 12, 31).day_number();
        let mut previous = None;
        for number in first..=last {
            let date = Moment::from_day_number(number).unwrap();
            assert_eq!(date.day_number(), number);
            assert_eq!(date.validate(), Ok(date));
            assert!(previous < Some(date));
            previous = Some(date);
        }
        for number in [i64::MIN, -1, first - 1, last + 1, i64::MAX] {
            assert_eq!(Moment::from_day_number(number), None, "{number}");
        }
    }

    #[test]
    fn reads_unix_time_before_and_after_the_epoch() {
        for (seconds, nanosecond, expected) in [
            (0, 0, "1970-01-01T00:00:00"),
            (-1, 999_000_000, "1969-12-31T23:59:59.999"),
            (1_772_721_007, 0, "2026-03-05T14:30:07"),
            (253_402_300_799, 1, "9999-12-31T23:59:59.000000001"),
        ] {
            let moment = Moment::from_unix_time(seconds, nanosecond).unwrap();
            assert_eq!(moment.iso_datetime_text(), expected);
        }
        assert_eq!(Moment::from_unix_time(253_402_300_800, 0), None);
        assert_eq!(Moment::from_unix_time(i64::MIN, 0), None);
    }

    #[test]
    fn notices_a_swapped_day_and_month() {
        let pattern = DatePattern::date("DD/MM/YYYY").unwrap();
        assert_eq!(
            pattern.read("03/14/2026").unwrap_err().to_string(),
            "month 14 does not exist, day and month look swapped"
        );
        assert_eq!(
            pattern.read("14/14/2026").unwrap_err().to_string(),
            "month 14 does not exist"
        );
    }

    #[test]
    fn refuses_ambiguous_or_incomplete_patterns() {
        for (pattern, expected) in [
            ("DD/MM/YY", PatternError::UnknownPart("YY".into())),
            ("dd/mm/yyyy", PatternError::UnknownPart("dd".into())),
            ("DD/MM", PatternError::Missing("YYYY")),
            ("DD/MM/YYYY DD", PatternError::Repeated("DD")),
            ("DD/MM/YYYY hh:mm", PatternError::TimeInDate("hh")),
        ] {
            assert_eq!(DatePattern::date(pattern), Err(expected), "{pattern}");
        }
        assert_eq!(
            DatePattern::datetime("DD/MM/YYYY"),
            Err(PatternError::Missing("hh"))
        );
    }
}
