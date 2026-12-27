use std::io;
use std::ops::ControlFlow;

use crate::check::Checked;
use crate::check::plan::Plan;
use crate::check::rows::Part;
use crate::keys::{Entry, KeyTable, UniqueKeys};
use crate::profile::Profile;
use crate::report::{Location, Report, Sample, Tallies, Tally, Unit};

pub struct Merger<'a> {
    plan: &'a Plan<'a>,
    report: Report,
    tallies: Tallies,
    across: Vec<(Tally, Option<UniqueKeys>)>,
    wanted: KeyTable,
    profile: Option<Profile>,
    failure: Option<io::Error>,
}

impl<'a> Merger<'a> {
    pub fn new(plan: &'a Plan<'a>, report: Report) -> Self {
        let uniques = plan.across.iter().filter(|check| check.is_unique()).count();
        let memory = plan.terms.options.key_memory / uniques.max(1);
        let across = plan.across.iter().map(|check| {
            let keys = check.is_unique().then(|| UniqueKeys::new(memory));
            (Tally::default(), keys)
        });
        Self {
            plan,
            report,
            tallies: Tallies::new(),
            across: across.collect(),
            wanted: KeyTable::default(),
            profile: plan.new_profile(),
            failure: None,
        }
    }

    pub fn add(&mut self, part: io::Result<Part>) -> ControlFlow<()> {
        if let Err(error) = part.and_then(|part| self.merge(part)) {
            self.failure = Some(error);
        }
        if self.failure.is_some() || self.report.stop.is_some() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }

    fn merge(&mut self, part: Part) -> io::Result<()> {
        let samples = self.plan.terms.options.samples;
        self.report.rows += part.rows;
        self.report.blank_lines += part.blank_lines;
        self.report.stop = part.stop;
        for key in part.wanted {
            self.wanted.insert(key, 1);
        }
        if let (Some(profile), Some(later)) = (&mut self.profile, part.profile) {
            profile.merge(later);
        }
        for (group, tally) in part.tallies {
            self.tallies
                .entry(group)
                .or_default()
                .append(samples, tally);
        }
        let mut entry = Entry::default();
        for ((tally, keys), found) in self.across.iter_mut().zip(part.across) {
            tally.append(samples, found.tally);
            let Some(keys) = keys else { continue };
            let mut log = found.keys.as_slice();
            while entry.read_from(&mut log)? {
                if let Some(first) = keys.first_position(&entry)? {
                    add_repeated(tally, samples, self.plan.unit, &entry, first);
                }
            }
        }
        Ok(())
    }

    pub fn finish(self) -> io::Result<Checked> {
        if let Some(error) = self.failure {
            return Err(error);
        }
        let samples = self.plan.terms.options.samples;
        let mut across = Vec::with_capacity(self.across.len());
        for (mut tally, keys) in self.across {
            if let Some(keys) = keys {
                keys.finish(&mut |entry, first| {
                    add_repeated(&mut tally, samples, self.plan.unit, entry, first);
                })?;
            }
            across.push(tally);
        }
        let mut report = self.report;
        report.findings = self.plan.findings(self.tallies, across);
        Ok(Checked {
            report,
            keys: self.wanted,
            profile: self.profile,
        })
    }
}

fn add_repeated(tally: &mut Tally, samples: usize, unit: Unit, entry: &Entry, first: u64) {
    tally.add(samples, entry.position, || {
        let place = |number| Location { unit, number };
        let note = format!("first seen in {}", place(first));
        Sample::of_many(place(entry.position), entry.shown(), Some(note))
    });
}
