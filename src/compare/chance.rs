use super::Pair;

const SIGNIFICANCE: f64 = 0.001;
const ONE_SIDED: f64 = 3.090_232;
const TWO_SIDED: f64 = 3.290_527;
const SMIRNOV: f64 = 1.949_475;
const FEWEST_EXPECTED: f64 = 5.0;

pub fn explains_counts(rows: Pair<u64>) -> bool {
    let (previous, current) = (rows.previous as f64, rows.current as f64);
    (previous - current).abs() <= TWO_SIDED * (previous + current).sqrt()
}

pub fn explains_absence(count: u64, present: u64, absent: u64, different: usize) -> bool {
    let share = present as f64 / (present + absent) as f64;
    let mut chance = different as f64;
    for _ in 0..count {
        chance *= share;
        if chance < SIGNIFICANCE {
            return false;
        }
    }
    true
}

pub fn explains_gap(distance: f64, values: Pair<u64>) -> bool {
    let (previous, current) = (values.previous as f64, values.current as f64);
    distance <= SMIRNOV * ((previous + current) / (previous * current)).sqrt()
}

pub fn explains_shares(counts: impl IntoIterator<Item = Pair<u64>>) -> bool {
    let counts: Vec<Pair<u64>> = counts.into_iter().collect();
    let total = counts.iter().fold(Pair::default(), Pair::plus);
    if total.previous == 0 || total.current == 0 {
        return true;
    }
    let rows = (total.previous + total.current) as f64;
    let smaller = total.previous.min(total.current) as f64;
    let is_common = |pair: &&Pair<u64>| {
        let both = (pair.previous + pair.current) as f64;
        both * smaller / rows >= FEWEST_EXPECTED
    };
    let (common, rare): (Vec<&Pair<u64>>, Vec<_>) = counts.iter().partition(is_common);
    let rare = rare.into_iter().fold(Pair::default(), Pair::plus);
    let groups: Vec<Pair<u64>> = common
        .into_iter()
        .copied()
        .chain([rare])
        .filter(|pair| pair.previous + pair.current > 0)
        .collect();
    let ratio = (total.current as f64 / total.previous as f64).sqrt();
    let statistic: f64 = groups
        .iter()
        .map(|pair| {
            let difference = pair.previous as f64 * ratio - pair.current as f64 / ratio;
            difference * difference / (pair.previous + pair.current) as f64
        })
        .sum();
    groups.len() < 2 || statistic <= chi_squared_limit(groups.len() - 1)
}

fn chi_squared_limit(freedom: usize) -> f64 {
    let freedom = freedom as f64;
    let spread = 2.0 / (9.0 * freedom);
    let root = 1.0 - spread + ONE_SIDED * spread.sqrt();
    freedom * root * root * root
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(previous: u64, current: u64) -> Pair<u64> {
        Pair { previous, current }
    }

    #[test]
    fn follows_the_published_limits_of_chi_squared() {
        for (freedom, published) in [(1, 10.828), (2, 13.816), (5, 20.515), (30, 59.703)] {
            let limit = chi_squared_limit(freedom);
            assert!(
                (limit / published - 1.0).abs() < 0.035,
                "{freedom}: {limit}"
            );
        }
        assert!((chi_squared_limit(100) / 149.449 - 1.0).abs() < 0.001);
    }

    #[test]
    fn the_same_difference_means_more_in_a_larger_file() {
        assert!(explains_shares([pair(5, 7), pair(5, 3)]));
        assert!(!explains_shares([pair(500, 700), pair(500, 300)]));
        assert!(explains_gap(0.2, pair(50, 50)));
        assert!(!explains_gap(0.2, pair(5_000, 5_000)));
        assert!(explains_counts(pair(10, 16)));
        assert!(!explains_counts(pair(1_000, 1_600)));
    }

    #[test]
    fn a_missing_value_needs_enough_rows_to_be_missed() {
        assert!(explains_absence(9, 100, 100, 1));
        assert!(!explains_absence(10, 100, 100, 1));
        assert!(explains_absence(15, 100, 100, 40));
        assert!(!explains_absence(16, 100, 100, 40));
        assert!(explains_absence(60, 1_000, 100, 1));
        assert!(!explains_absence(3, 10, 100, 1));
    }

    #[test]
    fn many_rare_values_are_judged_together() {
        let rare = |size: usize| (0..size).flat_map(|_| [pair(1, 0), pair(0, 1)]);
        assert!(explains_shares(rare(300)));
        assert!(!explains_shares(
            rare(300).chain([pair(700, 100), pair(0, 600)])
        ));
        assert!(explains_shares([]));
    }
}
