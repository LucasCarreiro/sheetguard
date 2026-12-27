use std::io::{self, Write};

use serde::Serialize;

use super::problem::{Problem, problems};
use super::{CheckRun, CheckedFile};
use crate::contract::Severity;
use crate::report::{Sample, Unit};

const VERSION: u32 = 1;

#[derive(Serialize)]
struct RunView<'a> {
    version: u32,
    contract: &'a str,
    status: &'static str,
    files: Vec<FileView<'a>>,
}

#[derive(Serialize)]
struct FileView<'a> {
    file: &'a str,
    status: &'static str,
    #[serde(flatten)]
    outcome: OutcomeView<'a>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum OutcomeView<'a> {
    Checked {
        rows: u64,
        blank_lines: u64,
        errors: u64,
        warnings: u64,
        problems: Vec<ProblemView<'a>>,
    },
    NotChecked {
        reason: &'a str,
    },
}

#[derive(Serialize)]
struct ProblemView<'a> {
    rule: &'static str,
    severity: &'static str,
    columns: Vec<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    position: Option<usize>,
    message: String,
    count: u64,
    samples: Vec<SampleView<'a>>,
}

#[derive(Serialize)]
struct SampleView<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    row: Option<u64>,
    values: &'a [String],
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<&'a str>,
}

pub fn write_check(out: &mut dyn Write, run: &CheckRun) -> io::Result<()> {
    write_view(
        out,
        &RunView {
            version: VERSION,
            contract: run.contract_name,
            status: run.verdict().name(),
            files: run.files.iter().map(view_file).collect(),
        },
    )
}

fn write_view(out: &mut dyn Write, view: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer_pretty(&mut *out, view)?;
    writeln!(out)
}

fn view_file(file: &CheckedFile) -> FileView<'_> {
    FileView {
        file: &file.name,
        status: file.verdict().name(),
        outcome: match &file.outcome {
            Err(reason) => OutcomeView::NotChecked { reason },
            Ok(report) => OutcomeView::Checked {
                rows: report.rows,
                blank_lines: report.blank_lines,
                errors: report.errors(),
                warnings: report.warnings(),
                problems: problems(report).into_iter().map(view_problem).collect(),
            },
        },
    }
}

fn view_problem(problem: Problem) -> ProblemView {
    ProblemView {
        rule: problem.rule,
        severity: match problem.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        },
        columns: problem.columns,
        position: problem.position,
        message: problem.message,
        count: problem.found.map_or(1, |found| found.count),
        samples: problem.samples.iter().map(view_sample).collect(),
    }
}

fn view_sample(sample: &Sample) -> SampleView<'_> {
    let number = |unit| (sample.location.unit == unit).then_some(sample.location.number);
    SampleView {
        line: number(Unit::Line),
        row: number(Unit::Row),
        values: &sample.values,
        note: sample.note.as_deref(),
    }
}
