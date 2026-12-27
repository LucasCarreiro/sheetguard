use std::io::{self, Write};

use super::change::{Note, describe_part, describe_values, groups};
use super::markup::Safe;
use super::outcome::{Outcome, State, outcomes};
use super::problem::Problem;
use super::text::totals;
use super::{CheckRun, CheckedFile, CompareRun, Verdict};
use crate::compare::{ColumnDrift, Drift, Share, Summary, ValueShares};
use crate::contract::Severity;
use crate::report::{Location, Report, Sample, Unit};
use crate::wording::{counted, grouped};

const STYLE: &str = include_str!("page.css");

pub fn write_check(out: &mut dyn Write, run: &CheckRun) -> io::Result<()> {
    let title = match run.files {
        [file] => format!("{} {}", file.verdict().word(), file.name),
        files => {
            let good = files.iter().filter(|file| meets(file)).count();
            format!("{good} of {} files meet the contract", files.len())
        }
    };
    open_page(out, &title)?;
    writeln!(
        out,
        "<p class=\"soft\">Checked against {}</p>",
        Safe(run.contract_name)
    )?;
    for file in run.files {
        writeln!(out, "<section>")?;
        write_heading(out, file.verdict(), &file.name)?;
        match &file.outcome {
            Err(reason) => writeln!(out, "<p>{}</p>", Safe(reason))?,
            Ok(report) => write_report(out, &outcomes(run.contract, report), report)?,
        }
        writeln!(out, "</section>")?;
    }
    close_page(out)
}

fn meets(file: &CheckedFile) -> bool {
    file.verdict() <= Verdict::Warned
}

fn open_page(out: &mut dyn Write, title: &str) -> io::Result<()> {
    let title = Safe(title);
    writeln!(
        out,
        "<!DOCTYPE html>
<html lang=\"en\">
<head>
<meta charset=\"utf-8\">
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">
<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">
<title>{title}</title>
<style>
{STYLE}</style>
</head>
<body>
<main>
<h1>{title}</h1>"
    )
}

fn close_page(out: &mut dyn Write) -> io::Result<()> {
    writeln!(out, "</main>\n</body>\n</html>")
}

fn write_heading(out: &mut dyn Write, verdict: Verdict, file: &str) -> io::Result<()> {
    let class = match verdict {
        Verdict::Passed => "passed",
        Verdict::Warned => "warned",
        Verdict::Failed | Verdict::NotChecked => "failed",
    };
    writeln!(
        out,
        "<h2><span class=\"verdict {class}\">{}</span>{}</h2>",
        verdict.word(),
        Safe(file)
    )
}

fn write_report(out: &mut dyn Write, outcomes: &[Outcome], report: &Report) -> io::Result<()> {
    writeln!(
        out,
        "<p>{} checked{}</p>",
        counted(report.rows, "row", "rows"),
        totals(report)
    )?;
    for outcome in outcomes {
        if outcome.problems.is_empty() {
            continue;
        }
        writeln!(out, "<h3>{}</h3>", Safe(&outcome.title))?;
        for problem in &outcome.problems {
            write_problem(out, problem)?;
        }
    }
    write_quiet_checks(out, outcomes)
}

fn write_problem(out: &mut dyn Write, problem: &Problem) -> io::Result<()> {
    let (class, label) = match problem.severity {
        Severity::Error => ("failed", "Error"),
        Severity::Warning => ("warned", "Warning"),
    };
    write!(
        out,
        "<p><span class=\"verdict {class}\">{label}</span>{}",
        Safe(&problem.message)
    )?;
    if let Some(found) = problem.counted() {
        write!(out, ": <span class=\"soft\">{found}</span>")?;
    }
    writeln!(out, "</p>")?;
    write_samples(out, problem)
}

fn write_samples(out: &mut dyn Write, problem: &Problem) -> io::Result<()> {
    let samples = problem.samples;
    let Some(first) = samples.first() else {
        return Ok(());
    };
    let has_values = samples.iter().any(|sample| !sample.values.is_empty());
    let has_notes = samples.iter().any(|sample| sample.note.is_some());
    write!(
        out,
        "<div class=\"scroll\"><table>\n<tr><th class=\"number\">{}</th>",
        unit(first.location)
    )?;
    if has_values && problem.columns.is_empty() {
        write!(out, "<th>Value</th>")?;
    } else if has_values {
        for column in &problem.columns {
            write!(out, "<th>{}</th>", Safe(column))?;
        }
    }
    if has_notes {
        write!(out, "<th>Reason</th>")?;
    }
    writeln!(out, "</tr>")?;
    for sample in samples {
        write_sample(out, sample, has_notes)?;
    }
    writeln!(out, "</table></div>")?;
    match problem.hidden() {
        0 => Ok(()),
        hidden => writeln!(out, "<p class=\"soft\">and {} more</p>", grouped(hidden)),
    }
}

fn unit(location: Location) -> &'static str {
    match location.unit {
        Unit::Line => "Line",
        Unit::Row => "Row",
    }
}

fn write_sample(out: &mut dyn Write, sample: &Sample, has_notes: bool) -> io::Result<()> {
    let number = grouped(sample.location.number);
    write!(out, "<tr><td class=\"number\">{number}</td>")?;
    for value in &sample.values {
        if value.is_empty() {
            write!(out, "<td class=\"soft\">empty</td>")?;
        } else {
            write!(out, "<td><code>{}</code></td>", Safe(value))?;
        }
    }
    if has_notes {
        let note = sample.note.as_deref().unwrap_or_default();
        write!(out, "<td>{}</td>", Safe(note))?;
    }
    writeln!(out, "</tr>")
}

fn write_quiet_checks(out: &mut dyn Write, outcomes: &[Outcome]) -> io::Result<()> {
    let passed: Vec<String> = outcomes
        .iter()
        .filter(|outcome| outcome.state == State::Passed)
        .map(|outcome| format!("<li>{}</li>", Safe(&outcome.title)))
        .collect();
    let skipped: Vec<String> = outcomes
        .iter()
        .filter_map(|outcome| match &outcome.state {
            State::Skipped(reason) => Some(format!(
                "<li>{} <span class=\"soft\">{}</span></li>",
                Safe(&outcome.title),
                Safe(reason)
            )),
            _ => None,
        })
        .collect();
    for (title, checks) in [("Not checked", skipped), ("Passed", passed)] {
        if !checks.is_empty() {
            writeln!(out, "<h3>{title}</h3>\n<ul>\n{}\n</ul>", checks.join("\n"))?;
        }
    }
    Ok(())
}

pub fn write_compare(out: &mut dyn Write, run: &CompareRun) -> io::Result<()> {
    let word = match run.outcome {
        Err(_) => "NOT COMPARED",
        Ok(drift) if drift.is_stable() => "STABLE",
        Ok(_) => "DRIFT",
    };
    open_page(out, &format!("{word} {}", run.current_name))?;
    writeln!(
        out,
        "<p class=\"soft\">Compared with {} by {}</p>",
        Safe(run.previous_name),
        Safe(run.contract_name)
    )?;
    match run.outcome {
        Err(reason) => writeln!(out, "<section><p>{}</p></section>", Safe(reason))?,
        Ok(drift) => {
            write_changes(out, drift)?;
            write_columns(out, drift)?;
        }
    }
    close_page(out)
}

fn write_changes(out: &mut dyn Write, drift: &Drift) -> io::Result<()> {
    if drift.is_stable() {
        return Ok(());
    }
    let changes = counted(drift.changes() as u64, "change", "changes");
    writeln!(out, "<section>\n<h2>{changes}</h2>")?;
    for group in groups(drift) {
        if group.notes.is_empty() {
            continue;
        }
        writeln!(out, "<h3>{}</h3>", Safe(&group.heading))?;
        for note in &group.notes {
            write_note(out, note)?;
        }
    }
    writeln!(out, "</section>")
}

fn write_note(out: &mut dyn Write, note: &Note) -> io::Result<()> {
    writeln!(out, "<p>{}</p>", Safe(&note.message))?;
    if let Some(sides) = &note.sides {
        writeln!(
            out,
            "<table>\n<tr><th>Before</th><td>{}</td></tr>\n<tr><th>Now</th><td>{}</td></tr>\n</table>",
            Safe(&sides.previous),
            Safe(&sides.current)
        )?;
    }
    note.values
        .map_or(Ok(()), |values| write_shares(out, values))
}

fn write_shares(out: &mut dyn Write, values: &ValueShares) -> io::Result<()> {
    writeln!(
        out,
        "<div class=\"scroll\"><table>\n<tr><th>Value</th><th>Before</th><th>Now</th></tr>"
    )?;
    for value in &values.largest {
        writeln!(
            out,
            "<tr><td><code>{}</code></td>{}{}</tr>",
            Safe(&value.value),
            share_cell(value.shares.previous),
            share_cell(value.shares.current)
        )?;
    }
    writeln!(out, "</table></div>")?;
    match values.count - values.largest.len() {
        0 => Ok(()),
        hidden => writeln!(
            out,
            "<p class=\"soft\">and {} more</p>",
            grouped(hidden as u64)
        ),
    }
}

fn share_cell(share: Share) -> String {
    format!(
        "<td class=\"share\"><span class=\"bar\" style=\"width: {:.1}%\"></span>{}</td>",
        share.fraction() * 100.0,
        describe_part(share)
    )
}

fn write_columns(out: &mut dyn Write, drift: &Drift) -> io::Result<()> {
    writeln!(
        out,
        "<section>\n<h2>Every column</h2>\n<p>{} before, {} now</p>\n<div class=\"scroll\"><table>",
        counted(drift.rows.previous, "row", "rows"),
        counted(drift.rows.current, "row", "rows")
    )?;
    writeln!(
        out,
        "<tr><th>Column</th><th></th><th>Empty</th><th>Values</th></tr>"
    )?;
    for column in &drift.columns {
        write_column(out, column)?;
    }
    writeln!(out, "</table></div>\n</section>")
}

fn write_column(out: &mut dyn Write, column: &ColumnDrift) -> io::Result<()> {
    let name = Safe(&column.name);
    if !column.is_compared {
        return writeln!(
            out,
            "<tr><td>{name}</td><td class=\"soft\" colspan=\"3\">not compared</td></tr>"
        );
    }
    let mark = if column.changes.is_empty() {
        ""
    } else {
        "<br><span class=\"verdict failed\">CHANGED</span>"
    };
    writeln!(
        out,
        "<tr><td rowspan=\"2\">{name} <span class=\"soft\">{}</span>{mark}</td>{}</tr>\n<tr>{}</tr>",
        column.type_name,
        summary_cells("before", column.summaries.previous.as_ref()),
        summary_cells("now", column.summaries.current.as_ref())
    )
}

fn summary_cells(side: &str, summary: Option<&Summary>) -> String {
    let side = format!("<td class=\"soft\">{side}</td>");
    let Some(summary) = summary else {
        return format!("{side}<td class=\"soft\" colspan=\"2\">not in the file</td>");
    };
    let empty = Share {
        count: summary.empty,
        of: summary.cells,
    };
    format!(
        "{side}<td>{}</td><td>{}</td>",
        describe_part(empty),
        Safe(&describe_values(&summary.values))
    )
}
