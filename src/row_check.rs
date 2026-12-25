use crate::contract::{Contract, Reference, RowRule, Severity};
use crate::keys::{KeySet, SeenKeys, write_key};
use crate::layout::Binding;
use crate::number::Overflow;
use crate::report::{Location, Rule, Tally};
use crate::row::Row;

#[derive(Debug)]
pub struct RowCheck<'a> {
    pub fields: Vec<usize>,
    pub severity: Severity,
    pub tally: Tally,
    columns: &'a [usize],
    test: Test<'a>,
}

#[derive(Debug)]
enum Test<'a> {
    Unique(SeenKeys),
    Reference(&'a Reference, &'a KeySet),
    Rule(&'a RowRule),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Repeated { first: Location },
    NotFound,
    RuleBroken,
    NotComputable(Overflow),
}

impl Failure {
    pub fn note(self) -> Option<String> {
        match self {
            Self::Repeated { first } => Some(format!("first seen in {first}")),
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
        let uniques = contract.uniques.iter().map(|unique| {
            let test = Test::Unique(SeenKeys::default());
            (&unique.columns, unique.severity, test)
        });
        let references = contract
            .references
            .iter()
            .zip(references)
            .map(|(reference, keys)| {
                let test = Test::Reference(reference, keys);
                (&reference.columns, reference.severity, test)
            });
        let rules = contract
            .rules
            .iter()
            .map(|rule| (&rule.columns, rule.severity, Test::Rule(rule)));
        uniques
            .chain(references)
            .chain(rules)
            .filter_map(|(columns, severity, test)| {
                Some(Self {
                    fields: fields_of(columns, bindings)?,
                    severity,
                    tally: Tally::default(),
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

    pub fn failure(&mut self, row: &Row, location: Location, key: &mut Vec<u8>) -> Option<Failure> {
        match &mut self.test {
            Test::Unique(seen) => {
                write_key(row, self.columns, key)?;
                let number = seen.first_position(key, location.number)?;
                Some(Failure::Repeated {
                    first: Location { number, ..location },
                })
            }
            Test::Reference(_, keys) => {
                write_key(row, self.columns, key)?;
                (!keys.contains(key)).then_some(Failure::NotFound)
            }
            Test::Rule(rule) => broken_rule(rule, row),
        }
    }

    pub fn rule(&self) -> Rule {
        match self.test {
            Test::Unique(_) => Rule::Unique,
            Test::Reference(..) => Rule::Reference,
            Test::Rule(_) => Rule::Condition,
        }
    }

    pub fn expectation(&self) -> String {
        match &self.test {
            Test::Unique(_) if self.columns.len() == 1 => "repeated, but must be unique".to_owned(),
            Test::Unique(_) => "repeated, but must be unique together".to_owned(),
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
