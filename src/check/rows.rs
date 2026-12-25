use crate::check::Terms;
use crate::contract::Severity;
use crate::layout::Binding;
use crate::report::{Finding, Location, Place, Recorder, Rule, Sample, Subject};
use crate::row::{Row, Value};
use crate::row_check::RowCheck;
use crate::rules::Violation;

pub trait SourceRow {
    fn location(&self, field: Option<usize>) -> Location;
    fn shown(&self, field: usize) -> String;
}

pub struct RowChecker<'a> {
    terms: Terms<'a>,
    names: &'a [String],
    bindings: &'a [Binding],
    recorder: Recorder,
    row_checks: Vec<RowCheck<'a>>,
    row: Row,
    key: Vec<u8>,
}

impl<'a> RowChecker<'a> {
    pub fn new(terms: Terms<'a>, names: &'a [String], bindings: &'a [Binding]) -> Self {
        Self {
            terms,
            names,
            bindings,
            recorder: Recorder::new(terms.options.samples),
            row_checks: RowCheck::all(terms.contract, terms.references, bindings),
            row: Row::new(terms.contract.columns.len()),
            key: Vec::new(),
        }
    }

    pub fn row(&self) -> &Row {
        &self.row
    }

    pub fn start_row(&mut self) {
        self.row.clear();
    }

    pub fn add_row_problem(&mut self, rule: Rule, sample: impl FnOnce() -> Sample) {
        self.recorder.add(Place::Rows, rule, sample);
    }

    pub fn check_cell(
        &mut self,
        Binding { column, field }: Binding,
        cell: Result<Option<Value<'_>>, Violation>,
        source: &impl SourceRow,
    ) {
        let rules = &self.terms.contract.columns[column];
        let recorder = &mut self.recorder;
        let mut add = |violation: Violation| {
            recorder.add(Place::Field(field), violation.rule(), || {
                let location = source.location(Some(field));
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
        for check in &mut self.row_checks {
            let location = source.location(check.only_field());
            if let Some(failure) = check.failure(&self.row, location, &mut self.key) {
                check.tally.add(self.terms.options.samples, || {
                    let values = check.fields.iter().map(|&field| source.shown(field));
                    Sample::of_many(location, values, failure.note())
                });
            }
        }
    }

    pub fn into_findings(self) -> Vec<Finding> {
        let Self {
            terms: Terms {
                contract, options, ..
            },
            names,
            bindings,
            ..
        } = self;
        let mut findings: Vec<(Vec<usize>, Finding)> = Vec::new();
        for (place, rule, tally) in self.recorder.into_tallies() {
            let bound = match place {
                Place::Rows => None,
                Place::Field(field) => bindings.iter().find(|binding| binding.field == field),
            };
            let (fields, severity, expectation) = match bound {
                None => (vec![], Severity::Error, row_expectation(rule, names.len())),
                Some(binding) => {
                    let column = &contract.columns[binding.column];
                    let severity = options.severity(column.severity);
                    (vec![binding.field], severity, column.expectation(rule))
                }
            };
            let finding = tally.into_finding(subject(names, &fields), rule, severity, expectation);
            findings.extend(finding.map(|finding| (fields, finding)));
        }
        for check in self.row_checks {
            let (rule, expectation) = (check.rule(), check.expectation());
            let severity = options.severity(check.severity);
            let subject = subject(names, &check.fields);
            let finding = check
                .tally
                .into_finding(subject, rule, severity, expectation);
            findings.extend(finding.map(|finding| (check.fields, finding)));
        }
        findings
            .sort_by(|(left, _), (right, _)| (left.len() > 1, left).cmp(&(right.len() > 1, right)));
        findings.into_iter().map(|(_, finding)| finding).collect()
    }
}

fn row_expectation(rule: Rule, width: usize) -> String {
    match rule {
        Rule::FieldCount => format!("wrong number of fields, the header has {width}"),
        Rule::Quoting => "quotes in the wrong place".to_owned(),
        other => other.name().to_owned(),
    }
}

fn subject(names: &[String], fields: &[usize]) -> Subject {
    match fields {
        [] => Subject::Rows,
        [field] => Subject::Column {
            name: names[*field].clone(),
            position: field + 1,
        },
        several => Subject::Columns(several.iter().map(|&field| names[field].clone()).collect()),
    }
}
