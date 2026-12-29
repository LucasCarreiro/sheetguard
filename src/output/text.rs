use std::io::{self, Write};

use super::change::{Note, describe_part, groups};
use super::problem::{Problem, problems};
use super::{CheckRun, CompareRun, Verdict};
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
    writeln!(out, "{}  {}", Verdict::of(report).word(), escaped(file))?;
    writeln!(
        out,
        "      {} checked against {}{}",
        counted(report.rows, "row", "rows"),
        escaped(contract),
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

pub fn write_compare(out: &mut dyn Write, run: &CompareRun) -> io::Result<()> {
    let Ok(drift) = run.outcome else {
        return Ok(());
    };
    let (word, changes) = match drift.changes() {
        0 => ("STABLE", String::new()),
        count => {
            let changes = counted(count as u64, "change", "changes");
            ("DRIFT", format!(", {changes} found"))
        }
    };
    let indent = " ".repeat(word.len() + 2);
    writeln!(out, "{word}  {}", escaped(run.current_name))?;
    writeln!(
        out,
        "{indent}compared with {} by {}{changes}",
        escaped(run.previous_name),
        escaped(run.contract_name)
    )?;
    for group in groups(drift) {
        if group.notes.is_empty() {
            continue;
        }
        writeln!(out, "\n{}", group.heading)?;
        for note in &group.notes {
            write_note(out, "  ", note)?;
        }
    }
    Ok(())
}

pub fn write_note(out: &mut dyn Write, indent: &str, note: &Note) -> io::Result<()> {
    writeln!(out, "{indent}{}", note.message)?;
    if let Some(sides) = &note.sides {
        writeln!(out, "{indent}  before  {}", sides.previous)?;
        writeln!(out, "{indent}  now     {}", sides.current)?;
    }
    let Some(values) = note.values else {
        return Ok(());
    };
    let shown: Vec<String> = values
        .largest
        .iter()
        .map(|value| format!("\"{}\"", printable(&value.value)))
        .collect();
    let width = shown.iter().map(|value| value.chars().count()).max();
    let width = width.unwrap_or(0);
    for (value, shown) in values.largest.iter().zip(&shown) {
        let before = describe_part(value.shares.previous);
        let now = describe_part(value.shares.current);
        writeln!(out, "{indent}  {shown:<width$}  {before} before, {now} now")?;
    }
    match values.count - values.largest.len() {
        0 => Ok(()),
        hidden => writeln!(out, "{indent}  and {} more", grouped(hidden as u64)),
    }
}
