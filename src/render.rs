use std::io::{self, Write};

use crate::contract::Severity;
use crate::layout::ColumnProblem;
use crate::report::{Finding, Report, Sample, Subject};

const MAX_SHOWN_CHARS: usize = 48;

pub fn render(out: &mut impl Write, file: &str, contract: &str, report: &Report) -> io::Result<()> {
    let verdict = match (report.errors(), report.warnings()) {
        (0, 0) => "PASS",
        (0, _) => "WARN",
        _ => "FAIL",
    };
    writeln!(out, "{verdict}  {file}")?;
    writeln!(
        out,
        "      {} checked against {contract}{}{}",
        counted(report.rows, "row", "rows"),
        problems(report),
        skipped(report)
    )?;

    if let Some(stop) = &report.stop {
        writeln!(out, "\nstopped early")?;
        writeln!(out, "  {stop}")?;
    }
    if let Some(expected) = report.missing_rows {
        writeln!(out, "\nrow count")?;
        writeln!(
            out,
            "  expected at least {}",
            counted(expected, "row", "rows")
        )?;
    }
    if !report.columns.is_empty() {
        writeln!(out, "\ncolumns")?;
        for problem in &report.columns {
            writeln!(out, "  {}", describe_column_problem(problem))?;
        }
    }
    let mut previous = None;
    for finding in &report.findings {
        if previous != Some(&finding.subject) {
            match &finding.subject {
                Subject::Rows => writeln!(out, "\nrows")?,
                Subject::Column { name, position } => {
                    writeln!(out, "\n{} (column {position})", printable(name))?;
                }
                Subject::Columns(names) => {
                    let names: Vec<String> = names.iter().map(|name| printable(name)).collect();
                    writeln!(out, "\n{}", names.join(", "))?;
                }
            }
        }
        previous = Some(&finding.subject);
        render_finding(out, finding)?;
    }
    Ok(())
}

fn render_finding(out: &mut impl Write, finding: &Finding) -> io::Result<()> {
    let unit = match finding.subject {
        Subject::Rows | Subject::Columns(_) => counted(finding.count, "row", "rows"),
        Subject::Column { .. } => counted(finding.count, "cell", "cells"),
    };
    let severity = match finding.severity {
        Severity::Error => "",
        Severity::Warning => "warning: ",
    };
    writeln!(out, "  {severity}{}: {unit}", escaped(&finding.expectation))?;
    let width = finding
        .samples
        .iter()
        .map(|sample| sample.location.to_string().len())
        .max()
        .unwrap_or(0);
    for sample in &finding.samples {
        writeln!(
            out,
            "    {:<width$}{}",
            sample.location.to_string(),
            describe_sample(sample)
        )?;
    }
    let hidden = finding.count - finding.samples.len() as u64;
    if hidden > 0 && !finding.samples.is_empty() {
        writeln!(out, "    and {} more", grouped(hidden))?;
    }
    Ok(())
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

fn describe_column_problem(problem: &ColumnProblem) -> String {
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

fn problems(report: &Report) -> String {
    let errors = counted(report.errors(), "error", "errors");
    let warnings = counted(report.warnings(), "warning", "warnings");
    match (report.errors(), report.warnings()) {
        (0, 0) => String::new(),
        (_, 0) => format!(", {errors} found"),
        (0, _) => format!(", {warnings} found"),
        _ => format!(", {errors} and {warnings} found"),
    }
}

fn skipped(report: &Report) -> String {
    match report.blank_lines {
        0 => String::new(),
        lines => format!(", {} ignored", counted(lines, "blank line", "blank lines")),
    }
}

pub fn counted(count: u64, one: &str, many: &str) -> String {
    let unit = if count == 1 { one } else { many };
    format!("{} {unit}", grouped(count))
}

pub fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let mut text = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

fn printable(text: &str) -> String {
    match text.char_indices().nth(MAX_SHOWN_CHARS) {
        Some((end, _)) => format!("{}...", escaped(&text[..end])),
        None => escaped(text),
    }
}

fn escaped(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for letter in text.chars() {
        if letter.is_control() {
            shown.extend(letter.escape_default());
        } else {
            shown.push(letter);
        }
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_large_counts() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1_000), "1,000");
        assert_eq!(grouped(12_345_678), "12,345,678");
    }

    #[test]
    fn neutralizes_control_characters_and_long_values() {
        assert_eq!(printable("a\u{1b}[31m\nb"), "a\\u{1b}[31m\\nb");
        assert_eq!(printable(&"x".repeat(60)), format!("{}...", "x".repeat(48)));
    }
}
