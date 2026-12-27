use std::io::{self, Write};

use super::problem::{Problem, problems};
use super::{CheckRun, Verdict};
use crate::contract::Severity;
use crate::report::{Report, Sample};
use crate::wording::{counted, escaped, grouped, printable};

pub fn write_check(out: &mut dyn Write, run: &CheckRun) -> io::Result<()> {
    let mut is_first = true;
    for file in run.files {
        if let Ok(report) = &file.outcome {
            if !is_first {
                writeln!(out)?;
            }
            write_report(out, &file.name, run.contract_name, report)?;
            is_first = false;
        }
    }
    Ok(())
}

fn write_report(
    out: &mut dyn Write,
    file: &str,
    contract: &str,
    report: &Report,
) -> io::Result<()> {
    writeln!(out, "{}  {file}", Verdict::of(report).word())?;
    writeln!(
        out,
        "      {} checked against {contract}{}",
        counted(report.rows, "row", "rows"),
        totals(report)
    )?;
    let problems = problems(report);
    let mut previous: Option<&Problem> = None;
    for problem in &problems {
        let is_same_group = previous.is_some_and(|previous| {
            previous.heading == problem.heading
                && (problem.found.is_none() || previous.columns == problem.columns)
        });
        if !is_same_group {
            writeln!(out, "\n{}", problem.heading)?;
        }
        write_problem(out, "  ", problem)?;
        previous = Some(problem);
    }
    Ok(())
}

pub fn write_problem(out: &mut dyn Write, indent: &str, problem: &Problem) -> io::Result<()> {
    let severity = match problem.severity {
        Severity::Error => "",
        Severity::Warning => "warning: ",
    };
    writeln!(out, "{indent}{severity}{}", escaped(&problem.summary()))?;
    let locations: Vec<String> = problem
        .samples
        .iter()
        .map(|sample| sample.location.to_string())
        .collect();
    let width = locations.iter().map(String::len).max().unwrap_or(0);
    for (sample, location) in problem.samples.iter().zip(&locations) {
        writeln!(
            out,
            "{indent}  {location:<width$}{}",
            describe_sample(sample)
        )?;
    }
    match problem.hidden() {
        0 => Ok(()),
        hidden => writeln!(out, "{indent}  and {} more", grouped(hidden)),
    }
}

fn describe_sample(sample: &Sample) -> String {
    let mut text = String::new();
    if sample.values.iter().any(|value| !value.is_empty()) {
        let quoted: Vec<String> = sample
            .values
            .iter()
            .map(|value| format!("\"{}\"", printable(value)))
            .collect();
        text.push_str("  ");
        text.push_str(&quoted.join(", "));
    }
    if let Some(note) = &sample.note {
        text.push_str("  ");
        text.push_str(&escaped(note));
    }
    text
}

pub fn totals(report: &Report) -> String {
    let errors = counted(report.errors(), "error", "errors");
    let warnings = counted(report.warnings(), "warning", "warnings");
    let mut text = match (report.errors(), report.warnings()) {
        (0, 0) => String::new(),
        (_, 0) => format!(", {errors} found"),
        (0, _) => format!(", {warnings} found"),
        _ => format!(", {errors} and {warnings} found"),
    };
    if report.blank_lines > 0 {
        let lines = counted(report.blank_lines, "blank line", "blank lines");
        text.push_str(&format!(", {lines} ignored"));
    }
    text
}
