use crate::check::Terms;
use crate::contract::Severity;
use crate::keys::Fingerprinter;
use crate::layout::Binding;
use crate::profile::Profile;
use crate::report::{Check, Finding, Place, Rule, Subject, Tallies, Tally, Unit};
use crate::row_check::RowCheck;

pub struct Plan<'a> {
    pub terms: Terms<'a>,
    pub names: Vec<String>,
    pub bindings: Vec<Binding>,
    pub across: Vec<RowCheck<'a>>,
    pub fingerprinter: Fingerprinter,
    pub unit: Unit,
}

impl<'a> Plan<'a> {
    pub fn new(terms: Terms<'a>, names: Vec<String>, bindings: Vec<Binding>, unit: Unit) -> Self {
        Self {
            across: RowCheck::all(terms.contract, terms.references, &bindings),
            fingerprinter: Fingerprinter::default(),
            terms,
            names,
            bindings,
            unit,
        }
    }

    pub fn findings(&self, tallies: Tallies, across: Vec<Tally>) -> Vec<Finding> {
        let Terms {
            contract, options, ..
        } = self.terms;
        let mut findings: Vec<(Vec<usize>, Finding)> = Vec::new();
        for ((place, rule), tally) in tallies {
            let bound = match place {
                Place::Rows => None,
                Place::Field(field) => self.bindings.iter().find(|bound| bound.field == field),
            };
            let (check, fields, severity, expectation) = match bound {
                None => (
                    Check::File,
                    vec![],
                    Severity::Error,
                    self.row_expectation(rule),
                ),
                Some(binding) => {
                    let column = &contract.columns[binding.column];
                    let severity = options.severity(column.severity);
                    let check = Check::Column(binding.column);
                    let expectation = column.expectation(rule);
                    (check, vec![binding.field], severity, expectation)
                }
            };
            let subject = self.subject(&fields);
            let finding = tally.into_finding(check, subject, rule, severity, expectation);
            findings.extend(finding.map(|finding| (fields, finding)));
        }
        for (check, tally) in self.across.iter().zip(across) {
            let finding = tally.into_finding(
                check.check,
                self.subject(&check.fields),
                check.rule(),
                options.severity(check.severity),
                check.expectation(),
            );
            findings.extend(finding.map(|finding| (check.fields.clone(), finding)));
        }
        findings
            .sort_by(|(left, _), (right, _)| (left.len() > 1, left).cmp(&(right.len() > 1, right)));
        findings.into_iter().map(|(_, finding)| finding).collect()
    }

    pub fn new_profile(&self) -> Option<Profile> {
        self.terms
            .profiler
            .map(|_| Profile::new(self.terms.contract, &self.bindings))
    }

    fn row_expectation(&self, rule: Rule) -> String {
        match rule {
            Rule::FieldCount => {
                format!(
                    "wrong number of fields, the header has {}",
                    self.names.len()
                )
            }
            Rule::Quoting => "quotes in the wrong place".to_owned(),
            Rule::NullBytes => {
                "null bytes, as if part of the file had never been written".to_owned()
            }
            Rule::RepeatedHeader => "the header again, as if two files had been joined".to_owned(),
            Rule::FinalNewline => "no line break at the end, the file may have been cut".to_owned(),
            other => other.name().to_owned(),
        }
    }

    fn subject(&self, fields: &[usize]) -> Subject {
        match fields {
            [] => Subject::Rows,
            [field] => Subject::Column {
                name: self.names[*field].clone(),
                position: field + 1,
            },
            several => Subject::Columns(
                several
                    .iter()
                    .map(|&field| self.names[field].clone())
                    .collect(),
            ),
        }
    }
}
