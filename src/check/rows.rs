use std::borrow::Cow;

use crate::check::plan::Plan;
use crate::contract::Column;
use crate::keys::{Entry, Fingerprint, write_key};
use crate::layout::Binding;
use crate::profile::Profile;
use crate::report::{Location, Place, Rule, Sample, Stop, Tallies, Tally, shortened};
use crate::row::{Row, Value};
use crate::row_check::Outcome;
use crate::rules::Violation;

pub trait SourceRow {
    fn location(&self, field: Option<usize>) -> Location;
    fn shown(&self, field: usize) -> Cow<'_, str>;
}

#[derive(Debug, Default)]
pub struct Part {
    pub rows: u64,
    pub blank_lines: u64,
    pub stop: Option<Stop>,
    pub tallies: Tallies,
    pub across: Vec<Across>,
    pub wanted: Vec<Fingerprint>,
    pub profile: Option<Profile>,
}

#[derive(Debug, Default)]
pub struct Across {
    pub tally: Tally,
    pub keys: Vec<u8>,
}

impl Part {
    fn new(plan: &Plan) -> Self {
        Self {
            across: plan.across.iter().map(|_| Across::default()).collect(),
            profile: plan.new_profile(),
            ..Self::default()
        }
    }
}

pub struct RowChecker<'a> {
    pub plan: &'a Plan<'a>,
    columns: Vec<Column>,
    part: Part,
    row: Row,
    key: Vec<u8>,
    entry: Entry,
}

impl<'a> RowChecker<'a> {
    pub fn new(plan: &'a Plan<'a>) -> Self {
        let columns = plan.terms.contract.columns.clone();
        Self {
            plan,
            part: Part::new(plan),
            row: Row::new(columns.len()),
            columns,
            key: Vec::new(),
            entry: Entry::default(),
        }
    }

    pub fn take_part(&mut self) -> Part {
        let next = Part {
            profile: self.part.profile.as_ref().map(Profile::next_part),
            ..Part::new(self.plan)
        };
        std::mem::replace(&mut self.part, next)
    }

    pub fn column(&self, binding: Binding) -> &Column {
        &self.columns[binding.column]
    }

    pub fn start_row(&mut self) {
        self.part.rows += 1;
        self.row.clear();
    }

    pub fn add_row_problem(
        &mut self,
        rule: Rule,
        location: Location,
        sample: impl FnOnce() -> Sample,
    ) {
        let samples = self.plan.terms.options.samples;
        let tally = self.part.tallies.entry((Place::Rows, rule)).or_default();
        tally.add(samples, location.number, sample);
    }

    pub fn check_cell(
        &mut self,
        Binding { column, field }: Binding,
        cell: Result<Option<Value<'_>>, Violation>,
        source: &impl SourceRow,
    ) {
        let rules = &self.columns[column];
        let samples = self.plan.terms.options.samples;
        let tallies = &mut self.part.tallies;
        let mut add = |violation: Violation| {
            let location = source.location(Some(field));
            let tally = tallies.entry((Place::Field(field), violation.rule()));
            tally.or_default().add(samples, location.number, || {
                Sample::of(location, &source.shown(field), violation.note())
            });
        };
        match cell {
            Err(violation) => add(violation),
            Ok(None) if rules.required => add(Violation::Missing),
            Ok(None) => self.row.set_empty(column),
            Ok(Some(value)) => {
                rules.check(value, add);
                self.row.set(column, value);
            }
        }
    }

    pub fn finish_row(&mut self, source: &impl SourceRow) {
        let samples = self.plan.terms.options.samples;
        for (check, found) in self.plan.across.iter().zip(&mut self.part.across) {
            let shown = || check.fields.iter().map(|&field| source.shown(field));
            let location = source.location(check.only_field());
            match check.apply(&self.row, &self.plan.fingerprinter, &mut self.key) {
                Outcome::Passed => {}
                Outcome::Failed(failure) => found.tally.add(samples, location.number, || {
                    Sample::of_many(location, shown(), failure.note())
                }),
                Outcome::Key(key) => {
                    self.entry.set(key, location.number);
                    if samples > 0 {
                        shown().for_each(|value| self.entry.show(shortened(&value)));
                    }
                    self.entry.append_to(&mut found.keys);
                }
            }
        }
        if let Some(wanted) = self.plan.terms.wanted
            && write_key(&self.row, wanted.columns, &mut self.key).is_some()
        {
            self.part.wanted.push(wanted.fingerprinter.read(&self.key));
        }
        if let Some(profile) = &mut self.part.profile
            && let Some(fingerprinter) = self.plan.terms.profiler
        {
            profile.add(&self.row, fingerprinter, &mut self.key, |field| {
                source.shown(field)
            });
        }
    }
}
