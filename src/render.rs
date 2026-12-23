use std::io::{self, Write};

use crate::layout::HeaderProblem;
use crate::report::{Finding, Report, Sample, Subject};

const MAX_SHOWN_CHARS: usize = 48;

pub fn render(out: &mut impl Write, file: &str, contract: &str, report: &Report) -> io::Result<()> {
    let rows = counted(report.rows, "row", "rows");
    if report.passed() {
        writeln!(out, "PASS  {file}")?;
        return writeln!(
            out,
            "      {rows} checked against {contract}{}",
            skipped(report)
        );
    }
    writeln!(out, "FAIL  {file}")?;
    writeln!(
        out,
        "      {rows} checked against {contract}, {} found{}",
        counted(report.problems(), "problem", "problems"),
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
    if !report.header.is_empty() {
        writeln!(out, "\nheader")?;
        for problem in &report.header {
            writeln!(out, "  {}", describe_header_problem(problem))?;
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
            }
        }
        previous = Some(&finding.subject);
        render_finding(out, finding)?;
    }
    Ok(())
}

fn render_finding(out: &mut impl Write, finding: &Finding) -> io::Result<()> {
    let unit = match finding.subject {
        Subject::Rows => counted(finding.count, "row", "rows"),
        Subject::Column { .. } => counted(finding.count, "cell", "cells"),
    };
    writeln!(out, "  {}: {unit}", escaped(&finding.expectation))?;
    let width = finding
        .samples
        .iter()
        .map(|sample| sample.line.to_string().len())
        .max()
        .unwrap_or(0);
    for sample in &finding.samples {
        writeln!(
            out,
            "    line {:<width$}{}",
            sample.line,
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
    if let Some(value) = sample.value.as_deref().filter(|value| !value.is_empty()) {
        text.push_str(&format!("  \"{}\"", printable(value)));
    }
    if let Some(note) = &sample.note {
        text.push_str("  ");
        text.push_str(&escaped(note));
    }
    text
}

fn describe_header_problem(problem: &HeaderProblem) -> String {
    match problem {
        HeaderProblem::Missing {
            name,
            lookalike: None,
        } => format!("{} is missing", printable(name)),
        HeaderProblem::Missing {
            name,
            lookalike: Some(found),
        } => format!(
            "{} is missing, column {} is called \"{}\"",
            printable(name),
            found.position,
            printable(&found.name)
        ),
        HeaderProblem::Unexpected { name, position } => format!(
            "\"{}\" (column {position}) is not in the contract",
            printable(name)
        ),
        HeaderProblem::Repeated {
            name,
            first,
            position,
        } => format!(
            "{} appears twice, in columns {first} and {position}",
            printable(name)
        ),
        HeaderProblem::Moved {
            name,
            position,
            after: Some(after),
        } => format!(
            "{} is out of order in column {position}, expected right after {}",
            printable(name),
            printable(after)
        ),
        HeaderProblem::Moved {
            name,
            position,
            after: None,
        } => format!(
            "{} is out of order in column {position}, expected first",
            printable(name)
        ),
    }
}

fn skipped(report: &Report) -> String {
    match report.blank_lines {
        0 => String::new(),
        lines => format!(", {} ignored", counted(lines, "blank line", "blank lines")),
    }
}

fn counted(count: u64, one: &str, many: &str) -> String {
    let unit = if count == 1 { one } else { many };
    format!("{} {unit}", grouped(count))
}

fn grouped(count: u64) -> String {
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
