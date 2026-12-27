use std::io::{self, Write};

use serde::Serialize;

use super::change::groups;
use super::problem::{Problem, problems};
use super::{CheckRun, CheckedFile, CompareRun};
use crate::compare::{Described, Drift, Summary, ValueShare};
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

#[derive(Serialize)]
struct CompareView<'a> {
    version: u32,
    contract: &'a str,
    status: &'static str,
    previous: SideView<'a>,
    current: SideView<'a>,
    #[serde(flatten)]
    outcome: DriftView<'a>,
}

#[derive(Serialize)]
struct SideView<'a> {
    file: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    rows: Option<u64>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum DriftView<'a> {
    Compared {
        changes: Vec<ChangeView<'a>>,
        columns: Vec<ColumnView<'a>>,
    },
    NotCompared {
        reason: &'a str,
    },
}

#[derive(Serialize)]
struct ChangeView<'a> {
    rule: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    column: Option<&'a str>,
    message: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    values: Vec<ValueView<'a>>,
}

#[derive(Serialize)]
struct ValueView<'a> {
    value: &'a str,
    previous: u64,
    current: u64,
}

#[derive(Serialize)]
struct ColumnView<'a> {
    column: &'a str,
    #[serde(rename = "type")]
    type_name: String,
    compared: bool,
    previous: Option<SummaryView<'a>>,
    current: Option<SummaryView<'a>>,
}

#[derive(Default, Serialize)]
struct SummaryView<'a> {
    position: usize,
    cells: u64,
    empty: u64,
    unreadable: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    different_values: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    median_length: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    median: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mean: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<&'a str>,
}

pub fn write_compare(out: &mut dyn Write, run: &CompareRun) -> io::Result<()> {
    let drift = run.outcome.ok();
    write_view(
        out,
        &CompareView {
            version: VERSION,
            contract: run.contract_name,
            status: match drift {
                None => "not-compared",
                Some(drift) if drift.is_stable() => "stable",
                Some(_) => "changed",
            },
            previous: SideView {
                file: run.previous_name,
                rows: drift.map(|drift| drift.rows.previous),
            },
            current: SideView {
                file: run.current_name,
                rows: drift.map(|drift| drift.rows.current),
            },
            outcome: match run.outcome {
                Ok(drift) => view_drift(drift),
                Err(reason) => DriftView::NotCompared { reason },
            },
        },
    )
}

fn view_drift(drift: &Drift) -> DriftView<'_> {
    let mut changes = Vec::with_capacity(drift.changes());
    for group in groups(drift) {
        for note in group.notes {
            let values = note.values.map_or(&[][..], |values| &values.largest);
            changes.push(ChangeView {
                rule: note.rule,
                column: group.column.map(|column| column.name.as_str()),
                message: note.message,
                values: values.iter().map(view_value).collect(),
            });
        }
    }
    let columns = drift.columns.iter().map(|column| ColumnView {
        column: &column.name,
        type_name: column.type_name.to_string(),
        compared: column.is_compared,
        previous: column.summaries.previous.as_ref().map(view_summary),
        current: column.summaries.current.as_ref().map(view_summary),
    });
    DriftView::Compared {
        changes,
        columns: columns.collect(),
    }
}

fn view_value(value: &ValueShare) -> ValueView<'_> {
    ValueView {
        value: &value.value,
        previous: value.shares.previous.count,
        current: value.shares.current.count,
    }
}

fn view_summary(summary: &Summary) -> SummaryView<'_> {
    let view = SummaryView {
        position: summary.position,
        cells: summary.cells,
        empty: summary.empty,
        unreadable: summary.unreadable,
        ..SummaryView::default()
    };
    match &summary.values {
        Described::Nothing => view,
        Described::Text {
            different,
            median_length,
        } => SummaryView {
            different_values: *different,
            median_length: Some(median_length),
            ..view
        },
        Described::Numbers {
            different,
            min,
            median,
            mean,
            max,
        } => SummaryView {
            different_values: *different,
            min: Some(min),
            median: Some(median),
            mean: mean.as_deref(),
            max: Some(max),
            ..view
        },
        Described::Period { first, last } => SummaryView {
            min: Some(first),
            max: Some(last),
            ..view
        },
    }
}
