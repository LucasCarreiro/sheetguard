use crate::contract::{Contract, Reference, RowRule, Severity};
use crate::keys::{Fingerprint, Fingerprinter, KeySet, write_key};
use crate::layout::Binding;
use crate::number::Overflow;
use crate::report::{Check, Rule};
use crate::row::Row;

#[derive(Debug)]
pub struct RowCheck<'a> {
    pub check: Check,
    pub fields: Vec<usize>,
    pub severity: Severity,
    columns: &'a [usize],
    test: Test<'a>,
}

#[derive(Debug, Clone, Copy)]
enum Test<'a> {
    Unique,
    Reference(&'a Reference, &'a KeySet),
    Rule(&'a RowRule),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Passed,
    Failed(Failure),
    Key(Fingerprint),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    NotFound,
    RuleBroken,
    NotComputable(Overflow),
}

impl Failure {
    pub fn note(self) -> Option<String> {
        match self {
            Self::NotComputable(overflow) => Some(overflow.to_string()),
            Self::NotFound | Self::RuleBroken => None,
        }
    }
}

impl<'a> RowCheck<'a> {
    pub fn all(
        contract: &'a Contract,
        references: &'a [KeySet],
        bindings: &[Binding],
    ) -> Vec<Self> {
        let uniques = contract.uniques.iter().enumerate().map(|(index, unique)| {
            let check = Check::Unique(index);
            (check, &unique.columns, unique.severity, Test::Unique)
        });
        let references = contract.references.iter().zip(references).enumerate().map(
            |(index, (reference, keys))| {
                let check = Check::Reference(index);
                let test = Test::Reference(reference, keys);
                (check, &reference.columns, reference.severity, test)
            },
        );
        let rules = contract.rules.iter().enumerate().map(|(index, rule)| {
            let test = Test::Rule(rule);
            (Check::Rule(index), &rule.columns, rule.severity, test)
        });
        uniques
            .chain(references)
            .chain(rules)
            .filter_map(|(check, columns, severity, test)| {
                Some(Self {
                    check,
                    fields: fields_of(columns, bindings)?,
                    severity,
                    columns,
                    test,
                })
            })
            .collect()
    }

    pub fn only_field(&self) -> Option<usize> {
        match self.fields.as_slice() {
            [field] => Some(*field),
            _ => None,
        }
    }

    pub fn is_unique(&self) -> bool {
        matches!(self.test, Test::Unique)
    }

    pub fn apply(&self, row: &Row, fingerprinter: &Fingerprinter, key: &mut Vec<u8>) -> Outcome {
        let failure = match self.test {
            Test::Rule(rule) => broken_rule(rule, row),
            Test::Unique | Test::Reference(..) if write_key(row, self.columns, key).is_none() => {
                None
            }
            Test::Unique => return Outcome::Key(fingerprinter.read(key)),
            Test::Reference(_, keys) => (!keys.contains(key)).then_some(Failure::NotFound),
        };
        failure.map_or(Outcome::Passed, Outcome::Failed)
    }

    pub fn rule(&self) -> Rule {
        match self.test {
            Test::Unique => Rule::Unique,
            Test::Reference(..) => Rule::Reference,
            Test::Rule(_) => Rule::Condition,
        }
    }

    pub fn expectation(&self) -> String {
        match &self.test {
            Test::Unique if self.columns.len() == 1 => "repeated, but must be unique".to_owned(),
            Test::Unique => "repeated, but must be unique together".to_owned(),
            Test::Reference(reference, _) => {
                let key: Vec<&str> = reference
                    .key
                    .iter()
                    .map(|part| part.name.as_str())
                    .collect();
                format!("not found in {} ({})", reference.name, key.join(", "))
            }
            Test::Rule(rule) => match (&rule.message, &rule.when) {
                (Some(message), _) => message.clone(),
                (None, None) => format!("breaks the rule {}", rule.check.source()),
                (None, Some(when)) => format!(
                    "breaks the rule {} when {}",
                    rule.check.source(),
                    when.source()
                ),
            },
        }
    }
}

fn fields_of(columns: &[usize], bindings: &[Binding]) -> Option<Vec<usize>> {
    columns
        .iter()
        .map(|&column| {
            bindings
                .iter()
                .find(|binding| binding.column == column)
                .map(|binding| binding.field)
        })
        .collect()
}

fn broken_rule(rule: &RowRule, row: &Row) -> Option<Failure> {
    if !rule.columns.iter().all(|&column| row.is_usable(column)) {
        return None;
    }
    let applies = match &rule.when {
        Some(when) => when.holds(row),
        None => Ok(Some(true)),
    };
    let holds = applies.and_then(|applies| match applies {
        Some(true) => rule.check.holds(row),
        _ => Ok(None),
    });
    match holds {
        Ok(Some(false)) => Some(Failure::RuleBroken),
        Ok(_) => None,
        Err(overflow) => Some(Failure::NotComputable(overflow)),
    }
}
