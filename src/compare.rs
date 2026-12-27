mod chance;
mod summary;
mod values;

use std::io::{self, BufRead};
use std::num::NonZeroUsize;

use crate::check::{Checked, Options, Terms, check_rows};
use crate::contract::{CompareRules, Contract, SameRows, TypeName};
use crate::input::Input;
use crate::keys::Fingerprinter;
use crate::layout::ColumnProblem;
pub use crate::profile::Limit;
use crate::profile::{ColumnProfile, Profile, Values};
use crate::report::Stop;
pub use summary::{Described, Summary};
pub use values::{Movement, ValueShare, ValueShares};

const FEWEST_DAYS: u64 = 7;
const ROUNDING: f64 = 1e-9;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pair<T> {
    pub previous: T,
    pub current: T,
}

impl<T> Pair<T> {
    pub fn map<U>(self, convert: impl Fn(T) -> U) -> Pair<U> {
        Pair {
            previous: convert(self.previous),
            current: convert(self.current),
        }
    }
}

impl Pair<u64> {
    fn plus(self, other: &Self) -> Self {
        Self {
            previous: self.previous + other.previous,
            current: self.current + other.current,
        }
    }

    fn of(self, totals: Self) -> Pair<Share> {
        Pair {
            previous: Share::new(self.previous, totals.previous),
            current: Share::new(self.current, totals.current),
        }
    }

    fn reversed(self) -> Self {
        Self {
            previous: self.current,
            current: self.previous,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Share {
    pub count: u64,
    pub of: u64,
}

impl Share {
    fn new(count: u64, of: u64) -> Self {
        Self { count, of }
    }

    pub fn fraction(self) -> f64 {
        if self.of == 0 {
            0.0
        } else {
            self.count as f64 / self.of as f64
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Drift {
    pub rows: Pair<u64>,
    pub changes: Vec<Change>,
    pub columns: Vec<ColumnDrift>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ColumnDrift {
    pub name: String,
    pub type_name: TypeName,
    pub is_compared: bool,
    pub summaries: Pair<Option<Summary>>,
    pub changes: Vec<Change>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Rows(Pair<u64>),
    SameRows,
    NotIn { file: Side, problem: ColumnProblem },
    Empty(Pair<Share>),
    Unreadable(Pair<Share>),
    Gone(ValueShares),
    New(ValueShares),
    Divided { moved: f64, values: ValueShares },
    Moved(Movement),
    Period(Pair<u64>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Key,
    Amount,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Previous,
    Current,
}

impl Drift {
    pub fn changes(&self) -> usize {
        let columns = self.columns.iter().map(|column| column.changes.len());
        self.changes.len() + columns.sum::<usize>()
    }

    pub fn is_stable(&self) -> bool {
        self.changes() == 0
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CompareError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("cannot be compared: {0}")]
    Stopped(Stop),
}

#[derive(Debug)]
pub struct Delivery {
    rows: u64,
    problems: Vec<ColumnProblem>,
    profile: Profile,
}

#[derive(Debug)]
pub struct Comparer<'a> {
    contract: &'a Contract,
    types: Contract,
    fingerprinter: Fingerprinter,
    options: Options,
}

impl<'a> Comparer<'a> {
    pub fn new(contract: &'a Contract, threads: NonZeroUsize) -> Self {
        Self {
            contract,
            types: contract.types_only(),
            fingerprinter: Fingerprinter::default(),
            options: Options {
                samples: 0,
                threads,
                ..Options::default()
            },
        }
    }

    pub fn read(&self, input: Input<impl BufRead + Send>) -> Result<Delivery, CompareError> {
        let terms = Terms {
            contract: &self.types,
            references: &[],
            options: self.options,
            wanted: None,
            profiler: Some(&self.fingerprinter),
        };
        let Checked {
            report, profile, ..
        } = check_rows(input, terms)?;
        match report.stop {
            Some(stop) => Err(CompareError::Stopped(stop)),
            None => Ok(Delivery {
                rows: report.rows,
                problems: report.columns,
                profile: profile.unwrap_or_default(),
            }),
        }
    }

    pub fn compare(&self, previous: &Delivery, current: &Delivery) -> Drift {
        let rows = Pair {
            previous: previous.rows,
            current: current.rows,
        };
        let columns = 0..self.contract.columns.len();
        Drift {
            rows,
            changes: self.file_changes(previous, current, rows),
            columns: columns
                .map(|index| self.compare_column(index, previous, current))
                .collect(),
        }
    }

    fn file_changes(
        &self,
        previous: &Delivery,
        current: &Delivery,
        rows: Pair<u64>,
    ) -> Vec<Change> {
        let limits = &self.contract.compare;
        let change = rows.previous.abs_diff(rows.current) as f64 / rows.previous as f64;
        if reaches(change, limits.rows) && !chance::explains_counts(rows) {
            return vec![Change::Rows(rows)];
        }
        let is_same = rows.previous == rows.current
            && rows.previous > 0
            && previous.profile.digest == current.profile.digest
            && previous.profile.columns.iter().any(Option::is_some);
        if is_same && limits.same_rows == SameRows::Reject {
            return vec![Change::SameRows];
        }
        Vec::new()
    }

    fn role(&self, index: usize) -> Role {
        let mut uniques = self.contract.uniques.iter();
        if uniques.any(|unique| unique.columns == [index]) {
            Role::Key
        } else if self.contract.columns[index].type_name == TypeName::Decimal {
            Role::Amount
        } else {
            Role::Other
        }
    }

    fn compare_column(&self, index: usize, previous: &Delivery, current: &Delivery) -> ColumnDrift {
        let column = &self.contract.columns[index];
        let sides = Pair {
            previous: previous.profile.columns.get(index),
            current: current.profile.columns.get(index),
        }
        .map(|profile| profile.and_then(Option::as_ref));
        let changes = match (sides.previous, sides.current) {
            (Some(previous), Some(current)) => {
                column_changes(&self.contract.compare, self.role(index), previous, current)
            }
            (None, Some(_)) => not_in(Side::Previous, previous, &column.name),
            (Some(_), None) => not_in(Side::Current, current, &column.name),
            (None, None) => Vec::new(),
        };
        ColumnDrift {
            name: column.name.clone(),
            type_name: column.type_name,
            is_compared: column.is_compared,
            summaries: sides.map(|profile| profile.map(Summary::of)),
            changes,
        }
    }
}

fn reaches(share: f64, limit: f64) -> bool {
    share > 0.0 && share >= limit - ROUNDING
}

fn not_in(file: Side, delivery: &Delivery, column: &str) -> Vec<Change> {
    let problems = delivery.problems.iter();
    problems
        .filter(|problem| problem.hides(column))
        .map(|problem| Change::NotIn {
            file,
            problem: problem.clone(),
        })
        .collect()
}

fn column_changes(
    limits: &CompareRules,
    role: Role,
    previous: &ColumnProfile,
    current: &ColumnProfile,
) -> Vec<Change> {
    let sides = Pair { previous, current };
    let cells = sides.map(ColumnProfile::cells);
    let share_change = |counts: Pair<u64>| {
        let shares = counts.of(cells);
        let change = shares.previous.fraction() - shares.current.fraction();
        let others = Pair {
            previous: cells.previous - counts.previous,
            current: cells.current - counts.current,
        };
        let is_large = reaches(change.abs(), limits.empty);
        (is_large && !chance::explains_shares([counts, others])).then_some(shares)
    };
    let mut changes = Vec::new();
    changes.extend(share_change(sides.map(|side| side.empty)).map(Change::Empty));
    changes.extend(share_change(sides.map(|side| side.unreadable)).map(Change::Unreadable));
    let readable = sides.map(|side| side.readable);
    if readable.previous == 0 || readable.current == 0 {
        return changes;
    }
    match (&previous.values, &current.values) {
        (Values::Moment(Some(before)), Values::Moment(Some(now))) => {
            let days = Pair {
                previous: before,
                current: now,
            }
            .map(|range| 1 + range.max.day_number().abs_diff(range.min.day_number()));
            let (shorter, longer) = (
                days.previous.min(days.current),
                days.previous.max(days.current),
            );
            if longer >= 2 * shorter && longer - shorter >= FEWEST_DAYS {
                changes.push(Change::Period(days));
            }
        }
        _ if role == Role::Key => {}
        (before, now) => changes.extend(values::changes(limits, role, before, now, readable)),
    }
    changes
}
