use crate::contract::Severity;
use crate::layout::ColumnProblem;
use crate::report::{Check, Finding, Report, Sample, Subject};
use crate::wording::{counted, escaped, printable};

#[derive(Debug, Clone)]
pub struct Problem<'a> {
    pub check: Check,
    pub rule: &'static str,
    pub severity: Severity,
    pub heading: String,
    pub columns: Vec<&'a str>,
    pub position: Option<usize>,
    pub message: String,
    pub found: Option<Found>,
    pub samples: &'a [Sample],
}

#[derive(Debug, Clone, Copy)]
pub struct Found {
    pub count: u64,
    one: &'static str,
    many: &'static str,
}

impl Problem<'_> {
    pub fn summary(&self) -> String {
        match self.counted() {
            Some(found) => format!("{}: {found}", self.message),
            None => self.message.clone(),
        }
    }

    pub fn counted(&self) -> Option<String> {
        self.found
            .map(|found| counted(found.count, found.one, found.many))
    }

    pub fn hidden(&self) -> u64 {
        match self.found {
            Some(found) if !self.samples.is_empty() => found.count - self.samples.len() as u64,
            _ => 0,
        }
    }
}

pub fn problems(report: &Report) -> Vec<Problem<'_>> {
    let of_the_file = |rule, heading: &str, message| Problem {
        check: Check::File,
        rule,
        severity: Severity::Error,
        heading: heading.to_owned(),
        columns: Vec::new(),
        position: None,
        message,
        found: None,
        samples: &[],
    };
    let mut problems = Vec::new();
    if let Some(stop) = &report.stop {
        problems.push(of_the_file(stop.name(), "stopped early", stop.to_string()));
    }
    if let Some(expected) = report.missing_rows {
        let message = format!("expected at least {}", counted(expected, "row", "rows"));
        problems.push(of_the_file("min-rows", "row count", message));
    }
    problems.extend(report.columns.iter().map(|problem| Problem {
        columns: vec![problem.column()],
        position: problem.position(),
        ..of_the_file(problem.rule(), "columns", describe_column_problem(problem))
    }));
    problems.extend(report.findings.iter().map(of_a_finding));
    problems
}

fn of_a_finding(finding: &Finding) -> Problem<'_> {
    let (heading, columns, position, one, many) = match &finding.subject {
        Subject::Rows => ("rows".to_owned(), vec![], None, "row", "rows"),
        Subject::Column { name, position } => (
            format!("{} (column {position})", printable(name)),
            vec![name.as_str()],
            Some(*position),
            "cell",
            "cells",
        ),
        Subject::Columns(names) => (
            listed(names.iter().map(String::as_str)),
            names.iter().map(String::as_str).collect(),
            None,
            "row",
            "rows",
        ),
    };
    Problem {
        check: finding.check,
        rule: finding.rule.name(),
        severity: finding.severity,
        heading,
        columns,
        position,
        message: finding.expectation.clone(),
        found: Some(Found {
            count: finding.count,
            one,
            many,
        }),
        samples: &finding.samples,
    }
}

pub fn listed<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let names: Vec<String> = names.into_iter().map(printable).collect();
    names.join(", ")
}

pub fn describe_column_problem(problem: &ColumnProblem) -> String {
    match problem {
        ColumnProblem::Missing {
            name,
            lookalike: None,
        } => format!("{} is missing", printable(name)),
        ColumnProblem::Missing {
            name,
            lookalike: Some(found),
        } => format!(
            "{} is missing, column {} is called \"{}\"",
            printable(name),
            found.position,
            printable(&found.name)
        ),
        ColumnProblem::Unexpected { name, position } => format!(
            "\"{}\" (column {position}) is not in the contract",
            printable(name)
        ),
        ColumnProblem::Repeated {
            name,
            first,
            position,
        } => format!(
            "{} appears twice, in columns {first} and {position}",
            printable(name)
        ),
        ColumnProblem::Moved {
            name,
            position,
            after: Some(after),
        } => format!(
            "{} is out of order in column {position}, expected right after {}",
            printable(name),
            printable(after)
        ),
        ColumnProblem::Moved {
            name,
            position,
            after: None,
        } => format!(
            "{} is out of order in column {position}, expected first",
            printable(name)
        ),
        ColumnProblem::OtherType {
            name,
            position,
            found,
            expected,
        } => format!(
            "{} (column {position}) holds {}, the contract says {expected}",
            printable(name),
            escaped(&found.to_string())
        ),
    }
}
