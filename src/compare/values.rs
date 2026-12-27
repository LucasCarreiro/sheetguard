use std::cmp::Reverse;
use std::collections::HashMap;
use std::hash::Hash;

use super::{Change, Pair, Role, Share, chance, reaches};
use crate::contract::CompareRules;
use crate::number::Decimal;
use crate::profile::{Gap, Histogram, Limit, NumberKey, Values, largest_gap};

const SHOWN_VALUES: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueShares {
    pub count: usize,
    pub total: Pair<Share>,
    pub largest: Vec<ValueShare>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueShare {
    pub value: String,
    pub shares: Pair<Share>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Movement {
    pub is_length: bool,
    pub limit: Limit,
    pub shares: Pair<Share>,
}

impl Movement {
    fn distance(&self) -> f64 {
        (self.shares.previous.fraction() - self.shares.current.fraction()).abs()
    }
}

pub fn changes(
    limits: &CompareRules,
    role: Role,
    previous: &Values,
    current: &Values,
    readable: Pair<u64>,
) -> Vec<Change> {
    let (by_value, movement) = match (previous, current) {
        (
            Values::Text { counts, lengths },
            Values::Text {
                counts: counts_now,
                lengths: lengths_now,
            },
        ) => {
            let known = counts.known().zip(counts_now.known());
            (
                known.map(|(before, now)| paired(before, now, String::clone)),
                movement(limits, lengths, lengths_now, true, readable),
            )
        }
        (Values::Number(before), Values::Number(now)) => {
            let known = before.counts.known().zip(now.counts.known());
            (
                known.map(|(before, now)| paired(before, now, shown_number)),
                movement(limits, &before.sizes, &now.sizes, false, readable),
            )
        }
        _ => return Vec::new(),
    };
    let by_value = by_value.unwrap_or_default();
    let Some(movement) = movement else {
        return value_changes(limits, by_value, readable);
    };
    let mut changes = if role == Role::Amount {
        Vec::new()
    } else {
        value_changes(limits, by_value, readable)
    };
    let covered = changes.iter().map(covered_share).fold(0.0, f64::max);
    if !reaches(covered, movement.distance()) {
        changes.push(Change::Moved(movement));
    }
    changes
}

fn covered_share(change: &Change) -> f64 {
    match change {
        Change::Gone(values) => values.total.previous.fraction(),
        Change::New(values) => values.total.current.fraction(),
        Change::Divided { moved, .. } => *moved,
        _ => 0.0,
    }
}

fn shown_number(&(units, scale): &NumberKey) -> String {
    Decimal::from_units(units, scale).map_or_else(String::new, |number| number.to_string())
}

type Counted = (String, Pair<u64>);

fn paired<K: Eq + Hash>(
    previous: &HashMap<K, u64>,
    current: &HashMap<K, u64>,
    shown: impl Fn(&K) -> String,
) -> Vec<Counted> {
    let before = previous.iter().map(|(value, &count)| {
        let pair = Pair {
            previous: count,
            current: current.get(value).copied().unwrap_or(0),
        };
        (shown(value), pair)
    });
    let new = current
        .iter()
        .filter(|(value, _)| !previous.contains_key(value));
    let new = new.map(|(value, &count)| {
        let pair = Pair {
            previous: 0,
            current: count,
        };
        (shown(value), pair)
    });
    let mut paired: Vec<Counted> = before.chain(new).collect();
    paired.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
    paired
}

fn value_changes(limits: &CompareRules, values: Vec<Counted>, readable: Pair<u64>) -> Vec<Change> {
    let different = values.len();
    let (common, others): (Vec<Counted>, Vec<_>) = values
        .into_iter()
        .partition(|(_, counts)| counts.previous > 0 && counts.current > 0);
    let (gone, new): (Vec<Counted>, Vec<_>) = others
        .into_iter()
        .partition(|(_, counts)| counts.current == 0);
    let gone = only_in_one(limits, gone, different, readable, |counts| counts);
    let new = only_in_one(limits, new, different, readable, Pair::reversed);
    gone.map(|values| Change::Gone(ranked(values, readable)))
        .into_iter()
        .chain(new.map(|values| Change::New(ranked(values, readable))))
        .chain(divided(limits, common, readable))
        .collect()
}

fn only_in_one(
    limits: &CompareRules,
    values: Vec<Counted>,
    different: usize,
    readable: Pair<u64>,
    turned: fn(Pair<u64>) -> Pair<u64>,
) -> Option<Vec<Counted>> {
    let Pair {
        previous: present,
        current: absent,
    } = turned(readable);
    let count = |(_, counts): &Counted| turned(*counts).previous;
    let share = |value: &Counted| Share::new(count(value), present).fraction();
    let mut missed: Vec<Counted> = values
        .into_iter()
        .filter(|value| !chance::explains_absence(count(value), present, absent, different))
        .collect();
    let together: f64 = missed.iter().map(share).sum();
    if !reaches(together, limits.shift) {
        missed.retain(|value| reaches(share(value), limits.value));
    }
    (!missed.is_empty()).then_some(missed)
}

fn divided(limits: &CompareRules, values: Vec<Counted>, readable: Pair<u64>) -> Option<Change> {
    let counts = || values.iter().map(|(_, counts)| counts);
    let total = counts().fold(Pair::default(), Pair::plus);
    let distance: f64 = counts()
        .map(|counts| counts.of(total))
        .map(|shares| (shares.previous.fraction() - shares.current.fraction()).abs())
        .sum();
    let common = total.of(readable);
    let moved = distance / 2.0 * common.previous.fraction().min(common.current.fraction());
    let is_change = reaches(moved, limits.shift) && !chance::explains_shares(counts().copied());
    is_change.then(|| Change::Divided {
        moved,
        values: ranked(values, readable),
    })
}

fn ranked(mut values: Vec<Counted>, readable: Pair<u64>) -> ValueShares {
    let total = values
        .iter()
        .map(|(_, counts)| counts)
        .fold(Pair::default(), Pair::plus);
    let distance = |counts: Pair<u64>| {
        let previous = u128::from(counts.previous) * u128::from(readable.current);
        let current = u128::from(counts.current) * u128::from(readable.previous);
        previous.abs_diff(current)
    };
    values.sort_by_cached_key(|(value, counts)| (Reverse(distance(*counts)), value.clone()));
    let count = values.len();
    let largest = values.into_iter().take(SHOWN_VALUES);
    ValueShares {
        count,
        total: total.of(readable),
        largest: largest
            .map(|(value, counts)| ValueShare {
                value,
                shares: counts.of(readable),
            })
            .collect(),
    }
}

fn movement(
    limits: &CompareRules,
    previous: &Histogram,
    current: &Histogram,
    is_length: bool,
    readable: Pair<u64>,
) -> Option<Movement> {
    let Gap { limit, seen } = largest_gap(previous, current, readable)?;
    let movement = Movement {
        is_length,
        limit,
        shares: seen.of(readable),
    };
    let distance = movement.distance();
    let is_change = reaches(distance, limits.shift) && !chance::explains_gap(distance, readable);
    is_change.then_some(movement)
}
