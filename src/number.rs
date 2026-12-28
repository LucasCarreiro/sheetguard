use std::cmp::Ordering;
use std::fmt;

const MAX_DIGITS: u32 = 38;
const MEAN_DECIMALS: u32 = 2;
const UNITS_LIMIT: i128 = 10i128.pow(MAX_DIGITS);

#[derive(Debug, Clone, Copy)]
pub struct Decimal {
    units: i128,
    scale: u32,
}

impl Decimal {
    pub fn scale(&self) -> u32 {
        self.scale
    }

    pub fn units(&self) -> i128 {
        self.units
    }

    pub fn from_units(units: i128, scale: u32) -> Option<Self> {
        let fits = scale <= MAX_DIGITS && units.unsigned_abs() < UNITS_LIMIT.unsigned_abs();
        fits.then_some(Self { units, scale })
    }

    pub fn digits(&self) -> u32 {
        self.units
            .unsigned_abs()
            .checked_ilog10()
            .map_or(1, |power| power + 1)
            .max(self.scale)
    }

    pub fn key(&self) -> (i128, u32) {
        let shortest = self.without_trailing_zeros();
        (shortest.units, shortest.scale)
    }

    pub fn negated(self) -> Self {
        Self {
            units: -self.units,
            ..self
        }
    }

    pub fn absolute(self) -> Self {
        Self {
            units: self.units.abs(),
            ..self
        }
    }

    pub fn plus(self, other: Self) -> Result<Self, Overflow> {
        let (left, right) = (
            self.without_trailing_zeros(),
            other.without_trailing_zeros(),
        );
        let scale = left.scale.max(right.scale);
        let units = left
            .units_at(scale)?
            .checked_add(right.units_at(scale)?)
            .ok_or(Overflow)?;
        Self::within_limits(units, scale)
    }

    pub fn times(self, other: Self) -> Result<Self, Overflow> {
        let (left, right) = (
            self.without_trailing_zeros(),
            other.without_trailing_zeros(),
        );
        let units = left.units.checked_mul(right.units).ok_or(Overflow)?;
        Self::within_limits(units, left.scale + right.scale)
    }

    pub fn divided_by(self, count: u64) -> Option<Self> {
        let count = i128::from(count);
        let units = self.units.checked_mul(10_i128.pow(MEAN_DECIMALS))?;
        let half = count / 2 * units.signum();
        let result = Self {
            units: units.checked_add(half)?.checked_div(count)?,
            scale: self.scale + MEAN_DECIMALS,
        };
        (result.scale <= MAX_DIGITS).then(|| result.without_trailing_zeros())
    }

    fn within_limits(units: i128, scale: u32) -> Result<Self, Overflow> {
        let result = Self { units, scale }.without_trailing_zeros();
        if result.scale > MAX_DIGITS || result.units.abs() >= UNITS_LIMIT {
            return Err(Overflow);
        }
        Ok(result)
    }

    fn units_at(&self, scale: u32) -> Result<i128, Overflow> {
        10i128
            .checked_pow(scale - self.scale)
            .and_then(|factor| self.units.checked_mul(factor))
            .ok_or(Overflow)
    }

    pub fn without_trailing_zeros(mut self) -> Self {
        while self.scale > 0 && self.units % 10 == 0 {
            self.units /= 10;
            self.scale -= 1;
        }
        self
    }

    fn split(&self) -> (i128, i128) {
        let one = 10i128.pow(self.scale);
        (self.units / one, self.units % one)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the calculation needs more than {MAX_DIGITS} digits")]
pub struct Overflow;

impl From<i64> for Decimal {
    fn from(value: i64) -> Self {
        Self {
            units: value.into(),
            scale: 0,
        }
    }
}

impl Ord for Decimal {
    fn cmp(&self, other: &Self) -> Ordering {
        if self.scale == other.scale {
            return self.units.cmp(&other.units);
        }
        let scale = self.scale.max(other.scale);
        let (left, left_fraction) = self.split();
        let (right, right_fraction) = other.split();
        left.cmp(&right).then_with(|| {
            let left_fraction = left_fraction * 10i128.pow(scale - self.scale);
            let right_fraction = right_fraction * 10i128.pow(scale - other.scale);
            left_fraction.cmp(&right_fraction)
        })
    }
}

impl PartialOrd for Decimal {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Decimal {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Decimal {}

impl fmt::Display for Decimal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (whole, fraction) = self.split();
        let sign = if self.units < 0 { "-" } else { "" };
        write!(formatter, "{sign}{}", whole.unsigned_abs())?;
        if self.scale > 0 {
            let width = self.scale as usize;
            write!(formatter, ".{:0width$}", fraction.unsigned_abs())?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NumberError {
    #[error("no digits")]
    NoDigits,
    #[error("spaces around the number")]
    SurroundingSpace,
    #[error("scientific notation")]
    ScientificNotation,
    #[error("`{found}` is not the decimal separator, `{expected}` is")]
    OtherSeparator { found: char, expected: char },
    #[error("thousands separator in the wrong place")]
    MisplacedThousands,
    #[error("unexpected {0:?}")]
    UnexpectedCharacter(char),
    #[error("more than {MAX_DIGITS} digits")]
    TooManyDigits,
    #[error("has a decimal part")]
    DecimalPart,
    #[error("not a finite number")]
    NotFinite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NumberFormat {
    pub decimal: char,
    pub thousands: Option<char>,
}

impl NumberFormat {
    pub const PLAIN: Self = Self {
        decimal: '.',
        thousands: None,
    };

    pub fn parse_integer(&self, text: &str) -> Result<Decimal, NumberError> {
        let number = self.parse(text)?;
        if text.contains(self.decimal) {
            return Err(NumberError::DecimalPart);
        }
        Ok(number)
    }

    pub fn parse(&self, text: &str) -> Result<Decimal, NumberError> {
        let (negative, body) = match text.strip_prefix('-') {
            Some(body) => (true, body),
            None => (false, text.strip_prefix('+').unwrap_or(text)),
        };
        let mut units: i128 = 0;
        let mut digits: u32 = 0;
        let mut scale: Option<u32> = None;
        let mut group: Option<u32> = None;
        for found in body.chars() {
            if let Some(digit) = found.to_digit(10) {
                units = units
                    .checked_mul(10)
                    .and_then(|units| units.checked_add(digit.into()))
                    .filter(|units| *units < UNITS_LIMIT)
                    .ok_or(NumberError::TooManyDigits)?;
                digits += 1;
                if let Some(counter) = scale.as_mut().or(group.as_mut()) {
                    *counter += 1;
                }
            } else if found == self.decimal && scale.is_none() {
                check_last_group(group)?;
                scale = Some(0);
            } else if Some(found) == self.thousands && !text.starts_with(found) {
                let complete = match group {
                    None => (1..=3).contains(&digits) && !body.starts_with('0'),
                    Some(length) => length == 3,
                };
                if scale.is_some() || !complete {
                    return Err(NumberError::MisplacedThousands);
                }
                group = Some(0);
            } else {
                return Err(self.explain(text, found));
            }
        }
        if digits == 0 {
            return Err(NumberError::NoDigits);
        }
        if scale.is_none() {
            check_last_group(group)?;
        }
        let scale = scale.unwrap_or(0);
        if scale > MAX_DIGITS {
            return Err(NumberError::TooManyDigits);
        }
        Ok(Decimal {
            units: if negative { -units } else { units },
            scale,
        })
    }

    fn explain(&self, text: &str, found: char) -> NumberError {
        if text.trim() != text {
            return NumberError::SurroundingSpace;
        }
        if matches!(found, 'e' | 'E') && is_scientific(text) {
            return NumberError::ScientificNotation;
        }
        if matches!(found, '.' | ',') && found != self.decimal {
            return NumberError::OtherSeparator {
                found,
                expected: self.decimal,
            };
        }
        NumberError::UnexpectedCharacter(found)
    }
}

fn check_last_group(group: Option<u32>) -> Result<(), NumberError> {
    match group {
        None | Some(3) => Ok(()),
        Some(_) => Err(NumberError::MisplacedThousands),
    }
}

fn is_scientific(text: &str) -> bool {
    text.split_once(['e', 'E'])
        .is_some_and(|(mantissa, exponent)| {
            mantissa.ends_with(|last: char| last.is_ascii_digit() || matches!(last, '.' | ','))
                && exponent.parse::<i32>().is_ok()
        })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use proptest::sample::select;

    use super::*;

    const COMMA: NumberFormat = NumberFormat {
        decimal: ',',
        thousands: Some('.'),
    };

    fn plain(text: &str) -> Decimal {
        NumberFormat::PLAIN.parse(text).unwrap()
    }

    #[test]
    fn reads_the_same_number_in_both_notations() {
        for (point, comma) in [
            ("1234.56", "1.234,56"),
            ("1234.56", "1234,56"),
            ("-0.5", "-,5"),
            ("1000000", "1.000.000"),
            ("+7", "7,"),
            ("0.00", "-0"),
        ] {
            assert_eq!(plain(point), COMMA.parse(comma).unwrap(), "{comma}");
        }
    }

    #[test]
    fn explains_why_a_number_was_refused() {
        for (format, text, expected) in [
            (COMMA, "12.34", NumberError::MisplacedThousands),
            (COMMA, "1234.567", NumberError::MisplacedThousands),
            (COMMA, "1.2345.678", NumberError::MisplacedThousands),
            (COMMA, "1.2345,0", NumberError::MisplacedThousands),
            (COMMA, "1,234.5", NumberError::MisplacedThousands),
            (COMMA, "1.234.", NumberError::MisplacedThousands),
            (COMMA, "0.500", NumberError::MisplacedThousands),
            (COMMA, "-012.345", NumberError::MisplacedThousands),
            (COMMA, "7,89E+12", NumberError::ScientificNotation),
            (COMMA, "1,2,3", NumberError::UnexpectedCharacter(',')),
            (COMMA, "", NumberError::NoDigits),
            (COMMA, "-", NumberError::NoDigits),
            (COMMA, ",", NumberError::NoDigits),
            (
                NumberFormat::PLAIN,
                "12,5",
                NumberError::OtherSeparator {
                    found: ',',
                    expected: '.',
                },
            ),
            (NumberFormat::PLAIN, " 12", NumberError::SurroundingSpace),
            (NumberFormat::PLAIN, "12 ", NumberError::SurroundingSpace),
            (
                NumberFormat::PLAIN,
                "12EA",
                NumberError::UnexpectedCharacter('E'),
            ),
            (
                NumberFormat::PLAIN,
                "--1",
                NumberError::UnexpectedCharacter('-'),
            ),
        ] {
            assert_eq!(format.parse(text), Err(expected), "{text}");
        }
    }

    #[test]
    fn refuses_a_decimal_part_in_integers() {
        assert_eq!(COMMA.parse_integer("1.250").unwrap(), Decimal::from(1250));
        assert_eq!(COMMA.parse_integer("12,0"), Err(NumberError::DecimalPart));
    }

    #[test]
    fn supports_a_space_as_thousands_separator() {
        let format = NumberFormat {
            decimal: ',',
            thousands: Some(' '),
        };
        assert_eq!(format.parse("12 500,00").unwrap(), Decimal::from(12_500));
        assert_eq!(format.parse(" 500"), Err(NumberError::SurroundingSpace));
    }

    #[test]
    fn compares_exactly_across_scales() {
        assert!(plain("0.1") < plain("0.10000000000000000001"));
        assert!(plain("-1.5") < plain("-1.25"));
        assert!(plain("-0.5") > plain("-1.2"));
        assert!(plain("-0.5") < plain("0.05"));
        assert_eq!(plain("2.50"), plain("2.5"));
        let largest = "9".repeat(38);
        let smallest = format!("0.{}1", "0".repeat(37));
        assert!(plain(&largest) > plain(&smallest));
    }

    #[test]
    fn calculates_without_rounding() {
        let sum = plain("0.1").plus(plain("0.2")).unwrap();
        assert_eq!(sum, plain("0.3"));
        let total = plain("3").times(plain("1249.90")).unwrap();
        assert_eq!(total, plain("3749.70"));
        let difference = plain("10").plus(plain("10.005").negated()).unwrap();
        assert_eq!(difference, plain("-0.005"));
        assert_eq!(difference.absolute(), plain("0.005"));
    }

    #[test]
    fn refuses_results_that_do_not_fit() {
        let large = plain(&"9".repeat(38));
        assert_eq!(large.plus(plain("1")), Err(Overflow));
        assert_eq!(large.plus(plain("0.1")), Err(Overflow));
        assert_eq!(large.times(plain("10")), Err(Overflow));
        assert_eq!(large.times(large), Err(Overflow));
        let tiny = plain(&format!("0.{}1", "0".repeat(37)));
        assert_eq!(tiny.times(plain("0.1")), Err(Overflow));
        assert_eq!(tiny.times(plain("10.0")).unwrap().to_string().len(), 39);
        assert_eq!(large.plus(large.negated()), Ok(plain("0")));
    }

    #[test]
    fn gives_equal_numbers_the_same_key() {
        for text in ["2.5", "2.50", "+2.500"] {
            assert_eq!(plain(text).key(), (25, 1), "{text}");
        }
        assert_eq!(plain("0.00").key(), plain("-0").key());
        assert_ne!(plain("25").key(), plain("2.5").key());
    }

    #[test]
    fn limits_numbers_to_38_digits() {
        assert_eq!(
            NumberFormat::PLAIN.parse(&"9".repeat(39)),
            Err(NumberError::TooManyDigits)
        );
        assert_eq!(
            NumberFormat::PLAIN.parse(&format!("0.{}", "0".repeat(39))),
            Err(NumberError::TooManyDigits)
        );
        assert_eq!(plain(&"0".repeat(60)), Decimal::from(0));
    }

    #[test]
    fn accepts_units_and_scale_within_38_digits() {
        let largest = 10i128.pow(38) - 1;
        assert_eq!(Decimal::from_units(-largest, 0).unwrap().digits(), 38);
        assert_eq!(Decimal::from_units(5, 38).unwrap().digits(), 38);
        assert_eq!(Decimal::from_units(0, 0).unwrap().digits(), 1);
        for (units, scale) in [(largest + 1, 0), (i128::MIN, 0), (1, 39)] {
            assert!(
                Decimal::from_units(units, scale).is_none(),
                "{units} {scale}"
            );
        }
    }

    #[test]
    fn prints_the_scale_it_was_written_with() {
        for text in ["0.01", "-0.50", "12", "-3.007"] {
            assert_eq!(plain(text).to_string(), text);
        }
    }

    const FORMATS: [NumberFormat; 3] = [
        NumberFormat::PLAIN,
        COMMA,
        NumberFormat {
            decimal: ',',
            thousands: Some(' '),
        },
    ];

    fn number() -> impl Strategy<Value = Decimal> {
        let units = prop_oneof![
            any::<i16>().prop_map(i128::from),
            1 - UNITS_LIMIT..UNITS_LIMIT
        ];
        (units, 0..=MAX_DIGITS).prop_map(|(units, scale)| Decimal { units, scale })
    }

    fn write(number: Decimal, format: NumberFormat) -> String {
        let text = number.to_string();
        let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
        let (sign, whole) = whole.split_at(usize::from(whole.starts_with('-')));
        let mut written = sign.to_owned();
        for (index, digit) in whole.chars().enumerate() {
            if index > 0 && (whole.len() - index).is_multiple_of(3) {
                written.extend(format.thousands);
            }
            written.push(digit);
        }
        if !fraction.is_empty() {
            written.push(format.decimal);
            written += fraction;
        }
        written
    }

    fn aligned(number: Decimal) -> (bool, String) {
        let zeros = "0".repeat((MAX_DIGITS - number.scale) as usize);
        let digits = format!("{:038}{zeros}", number.units.unsigned_abs());
        (number.units < 0, format!("{digits:0>76}"))
    }

    proptest! {
        #[test]
        fn reads_back_every_number_it_writes(number in number(), format in select(&FORMATS)) {
            let read = format.parse(&write(number, format)).unwrap();
            prop_assert_eq!((read.units, read.scale), (number.units, number.scale));
        }

        #[test]
        fn orders_numbers_of_any_size_like_their_digits(left in number(), right in number()) {
            let expected = match (aligned(left), aligned(right)) {
                ((_, left), (_, right)) if left == right && !left.contains(|digit| digit != '0') => {
                    Ordering::Equal
                }
                ((false, left), (false, right)) => left.cmp(&right),
                ((true, left), (true, right)) => right.cmp(&left),
                ((left, _), (right, _)) => right.cmp(&left),
            };
            prop_assert_eq!(left.cmp(&right), expected);
            prop_assert_eq!(left.key() == right.key(), expected == Ordering::Equal);
        }

        #[test]
        fn calculates_like_whole_numbers(
            (left, right) in any::<(i64, i64)>(),
            (left_scale, right_scale) in (0..=9_u32, 0..=9_u32),
        ) {
            let at_nine = |units, scale| i128::from(units) * 10_i128.pow(9 - scale);
            let sum = at_nine(left, left_scale) + at_nine(right, right_scale);
            let product = i128::from(left) * i128::from(right);
            let decimal = |units, scale| Decimal::from_units(units, scale).unwrap();
            let left = decimal(left.into(), left_scale);
            let right = decimal(right.into(), right_scale);
            prop_assert_eq!(left.plus(right).unwrap().key(), decimal(sum, 9).key());
            let expected = decimal(product, left_scale + right_scale);
            prop_assert_eq!(left.times(right).unwrap().key(), expected.key());
        }
    }
}
