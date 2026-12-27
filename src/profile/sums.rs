use crate::number::Decimal;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sums {
    by_scale: Vec<(u32, i128)>,
    is_too_large: bool,
}

impl Sums {
    pub fn add(&mut self, number: Decimal) {
        self.add_units(number.scale(), number.units());
    }

    pub fn merge(&mut self, later: &Self) {
        self.is_too_large |= later.is_too_large;
        for &(scale, units) in &later.by_scale {
            self.add_units(scale, units);
        }
    }

    fn add_units(&mut self, scale: u32, units: i128) {
        match self.by_scale.iter_mut().find(|(known, _)| *known == scale) {
            None => self.by_scale.push((scale, units)),
            Some((_, sum)) => match sum.checked_add(units) {
                Some(total) => *sum = total,
                None => self.is_too_large = true,
            },
        }
    }

    pub fn mean(&self, count: u64) -> Option<Decimal> {
        if self.is_too_large || count == 0 {
            return None;
        }
        let mut total = Decimal::from(0);
        for &(scale, units) in &self.by_scale {
            total = total.plus(Decimal::from_units(units, scale)?).ok()?;
        }
        total.divided_by(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::number::NumberFormat;

    fn number(text: &str) -> Decimal {
        NumberFormat::PLAIN.parse(text).unwrap()
    }

    fn mean(numbers: &[&str]) -> Option<String> {
        let mut sums = Sums::default();
        for text in numbers {
            let mut part = Sums::default();
            part.add(number(text));
            sums.merge(&part);
        }
        let mean = sums.mean(numbers.len() as u64)?;
        Some(mean.to_string())
    }

    #[test]
    fn finds_the_mean_of_numbers_with_different_scales() {
        for (numbers, expected) in [
            (&["0.1", "0.20", "3"][..], "1.1"),
            (&["1", "2"], "1.5"),
            (&["1", "1", "0"], "0.67"),
            (&["-0.01", "-0.01", "0.00"], "-0.0067"),
            (&["-5", "5"], "0"),
        ] {
            assert_eq!(mean(numbers).as_deref(), Some(expected), "{numbers:?}");
        }
        assert_eq!(mean(&[]), None);
    }

    #[test]
    fn has_no_mean_when_the_sum_does_not_fit() {
        let largest = "9".repeat(38);
        assert_eq!(mean(&[&largest, &largest]), None);
        assert_eq!(mean(&[largest.as_str(); 20]), None);
    }
}
