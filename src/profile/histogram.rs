use std::collections::{BTreeSet, HashMap};

use crate::compare::Pair;
use crate::number::Decimal;

const LEADING_DIGITS: u32 = 3;
const FIRST_LEADING: i32 = 100;
const STEPS: i32 = 900;
const LOWEST_POWER: i32 = -40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Bucket(i32);

impl Bucket {
    fn of(number: Decimal) -> Self {
        let size = number.units().unsigned_abs();
        let Some(length) = size.checked_ilog10().map(|power| power + 1) else {
            return Self(0);
        };
        let leading = if length > LEADING_DIGITS {
            size / 10_u128.pow(length - LEADING_DIGITS)
        } else {
            size * 10_u128.pow(LEADING_DIGITS - length)
        };
        let power = length as i32 - LEADING_DIGITS as i32 - number.scale() as i32;
        let place = (power - LOWEST_POWER) * STEPS + leading as i32 - FIRST_LEADING + 1;
        Self(if number.units() < 0 { -place } else { place })
    }

    fn start(self) -> String {
        if self.0 == 0 {
            return "0".to_owned();
        }
        let sign = if self.0 < 0 { "-" } else { "" };
        let (leading, power) = self.digits();
        format!("{sign}{}", scaled(leading, power))
    }

    fn limit_before(self, next: Self) -> Limit {
        if next.0 < 0 {
            Limit::UpTo(self.start())
        } else {
            Limit::Below(next.start())
        }
    }

    fn digits(self) -> (i32, i32) {
        let place = self.0.abs() - 1;
        (place % STEPS + FIRST_LEADING, place / STEPS + LOWEST_POWER)
    }
}

fn scaled(leading: i32, power: i32) -> String {
    let digits = leading.to_string();
    if power >= 0 {
        return digits + &"0".repeat(power as usize);
    }
    let decimals = power.unsigned_abs() as usize;
    let padded = format!("{digits:0>width$}", width = decimals + 1);
    let (whole, fraction) = padded.split_at(padded.len() - decimals);
    let fraction = fraction.trim_end_matches('0');
    if fraction.is_empty() {
        whole.to_owned()
    } else {
        format!("{whole}.{fraction}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Limit {
    Below(String),
    UpTo(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Histogram {
    counts: HashMap<Bucket, u64>,
}

impl Histogram {
    pub fn add(&mut self, number: Decimal) {
        *self.counts.entry(Bucket::of(number)).or_default() += 1;
    }

    pub fn merge(&mut self, later: Self) {
        for (bucket, count) in later.counts {
            *self.counts.entry(bucket).or_default() += count;
        }
    }

    pub fn median(&self) -> Option<String> {
        let total: u64 = self.counts.values().sum();
        let mut buckets: Vec<_> = self.counts.iter().collect();
        buckets.sort_unstable();
        let mut seen = 0;
        buckets.into_iter().find_map(|(bucket, count)| {
            seen += count;
            (seen >= total.div_ceil(2)).then(|| bucket.start())
        })
    }

    fn count(&self, bucket: Bucket) -> u64 {
        self.counts.get(&bucket).copied().unwrap_or(0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gap {
    pub limit: Limit,
    pub seen: Pair<u64>,
}

pub fn largest_gap(previous: &Histogram, current: &Histogram, totals: Pair<u64>) -> Option<Gap> {
    let buckets: BTreeSet<Bucket> = previous
        .counts
        .keys()
        .chain(current.counts.keys())
        .copied()
        .collect();
    let mut seen = Pair::default();
    let mut largest: Option<(u128, Gap)> = None;
    for (&bucket, &next) in buckets.iter().zip(buckets.iter().skip(1)) {
        seen.previous += previous.count(bucket);
        seen.current += current.count(bucket);
        let before = u128::from(seen.previous) * u128::from(totals.current);
        let now = u128::from(seen.current) * u128::from(totals.previous);
        let distance = before.abs_diff(now);
        if largest.as_ref().is_none_or(|(known, _)| distance > *known) {
            let limit = bucket.limit_before(next);
            largest = Some((distance, Gap { limit, seen }));
        }
    }
    largest.map(|(_, gap)| gap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::number::NumberFormat;

    fn number(text: &str) -> Decimal {
        NumberFormat::PLAIN.parse(text).unwrap()
    }

    fn histogram(numbers: &[&str]) -> Histogram {
        let mut histogram = Histogram::default();
        numbers.iter().for_each(|text| histogram.add(number(text)));
        histogram
    }

    fn pair(previous: u64, current: u64) -> Pair<u64> {
        Pair { previous, current }
    }

    #[test]
    fn keeps_three_digits_whatever_the_size_of_the_number() {
        let largest = "9".repeat(38);
        let smallest = format!("0.{}1", "0".repeat(37));
        for (text, start) in [
            ("0", "0"),
            ("0.00", "0"),
            ("7", "7"),
            ("7.10", "7.1"),
            ("19.99", "19.9"),
            ("999.9", "999"),
            ("123456", "123000"),
            ("0.04567", "0.0456"),
            ("-19.99", "-19.9"),
            (&largest, &format!("999{}", "0".repeat(35))),
            (&smallest, &smallest),
        ] {
            assert_eq!(Bucket::of(number(text)).start(), start, "{text}");
        }
    }

    #[test]
    fn buckets_follow_the_order_of_the_numbers() {
        let mut texts = Vec::new();
        for scale in [0, 2, 38] {
            for units in [1, 9, 10, 99, 100, 999, 1_000, 12_345, 99_999, 100_000] {
                for sign in [-1, 1] {
                    texts.push(Decimal::from_units(sign * units, scale).unwrap());
                }
            }
        }
        texts.sort();
        let buckets: Vec<Bucket> = texts.into_iter().map(Bucket::of).collect();
        assert!(buckets.is_sorted());
    }

    #[test]
    fn finds_the_median() {
        for (numbers, expected) in [
            (&[][..], None),
            (&["5"], Some("5")),
            (&["9", "1", "5"], Some("5")),
            (&["1", "2", "3", "4"], Some("2")),
            (&["-3", "0", "1234"], Some("0")),
        ] {
            assert_eq!(histogram(numbers).median().as_deref(), expected);
        }
    }

    #[test]
    fn finds_where_two_files_differ_most() {
        let previous = histogram(&["1", "2", "3", "4"]);
        let current = histogram(&["3", "4", "5", "6", "7"]);
        let gap = largest_gap(&previous, &current, pair(4, 5)).unwrap();
        assert_eq!(gap.limit, Limit::Below("5".into()));
        assert_eq!(gap.seen, pair(4, 2));
        let one = histogram(&["1"]);
        assert_eq!(largest_gap(&one, &one, pair(1, 1)), None);
    }

    #[test]
    fn a_limit_is_true_for_every_number_before_it() {
        for (numbers, limit) in [
            (["19.99", "20"], Limit::Below("20".into())),
            (["19.99", "31.47"], Limit::Below("31.4".into())),
            (["-5", "0"], Limit::Below("0".into())),
            (["-5", "3"], Limit::Below("3".into())),
            (["-19.99", "-1.5"], Limit::UpTo("-19.9".into())),
        ] {
            let [low, high] = numbers.map(|text| histogram(&[text]));
            let gap = largest_gap(&low, &high, pair(1, 1)).unwrap();
            assert_eq!(gap.limit, limit, "{numbers:?}");
        }
    }
}
