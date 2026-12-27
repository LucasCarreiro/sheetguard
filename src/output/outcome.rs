use super::problem::{Problem, listed, problems};
use crate::contract::{Column, Contract, Severity};
use crate::report::{Check, Report};
use crate::wording::escaped;

#[derive(Debug)]
pub struct Outcome<'a> {
    pub title: String,
    pub state: State,
    pub problems: Vec<Problem<'a>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Passed,
    Warned,
    Failed,
    Skipped(String),
}

pub fn outcomes<'a>(contract: &Contract, report: &'a Report) -> Vec<Outcome<'a>> {
    let mut problems = problems(report);
    checks(contract)
        .map(|(check, columns, title)| {
            let own: Vec<Problem> = problems
                .extract_if(.., |problem| problem.check == check)
                .collect();
            let state = if own
                .iter()
                .any(|problem| problem.severity == Severity::Error)
            {
                State::Failed
            } else if let Some(reason) = reason_to_skip(contract, report, check, columns) {
                State::Skipped(reason)
            } else if own.is_empty() {
                State::Passed
            } else {
                State::Warned
            };
            Outcome {
                title: escaped(&title),
                state,
                problems: own,
            }
        })
        .collect()
}

fn checks(contract: &Contract) -> impl Iterator<Item = (Check, Vec<usize>, String)> {
    let names = |columns: &[usize]| {
        listed(
            columns
                .iter()
                .map(|&column| contract.columns[column].name.as_str()),
        )
    };
    let file = (Check::File, Vec::new(), "file structure".to_owned());
    let columns = contract
        .columns
        .iter()
        .enumerate()
        .map(|(index, column)| (Check::Column(index), vec![index], column.name.clone()));
    let uniques = contract
        .uniques
        .iter()
        .enumerate()
        .map(move |(index, unique)| {
            let title = format!("{} never repeats", names(&unique.columns));
            (Check::Unique(index), unique.columns.clone(), title)
        });
    let references = contract
        .references
        .iter()
        .enumerate()
        .map(move |(index, reference)| {
            let title = format!("{} exists in {}", names(&reference.columns), reference.name);
            (Check::Reference(index), reference.columns.clone(), title)
        });
    let rules = contract.rules.iter().enumerate().map(|(index, rule)| {
        let title = match &rule.when {
            Some(when) => format!("{} when {}", rule.check.source(), when.source()),
            None => rule.check.source().to_owned(),
        };
        (Check::Rule(index), rule.columns.clone(), title)
    });
    std::iter::once(file)
        .chain(columns)
        .chain(uniques)
        .chain(references)
        .chain(rules)
}

fn reason_to_skip(
    contract: &Contract,
    report: &Report,
    check: Check,
    columns: Vec<usize>,
) -> Option<String> {
    if check == Check::File {
        return None;
    }
    if report.stop.is_some() {
        return Some("the file was not read to the end".to_owned());
    }
    let is_hidden = |column: &Column| {
        let mut problems = report.columns.iter();
        problems.any(|problem| problem.hides(&column.name))
    };
    let hidden = columns
        .into_iter()
        .map(|column| &contract.columns[column])
        .find(|column| is_hidden(column))?;
    Some(format!(
        "the file has no usable column {}",
        listed([hidden.name.as_str()])
    ))
}
