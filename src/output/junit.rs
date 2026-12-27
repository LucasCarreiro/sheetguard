use std::io::{self, Write};

use super::CheckRun;
use super::markup::Safe;
use super::outcome::{State, outcomes};
use super::text::write_problem;

struct Suite {
    name: String,
    cases: Vec<Case>,
}

struct Case {
    name: String,
    result: CaseResult,
    details: String,
}

impl Case {
    fn not_run(name: &str, reason: &str) -> Self {
        Self {
            name: name.to_owned(),
            result: CaseResult::NotRun {
                reason: reason.to_owned(),
            },
            details: String::new(),
        }
    }
}

enum CaseResult {
    Passed,
    Failed { kind: &'static str },
    NotRun { reason: String },
    Skipped { reason: String },
}

pub fn write_check(out: &mut dyn Write, run: &CheckRun) -> io::Result<()> {
    let mut suites = Vec::with_capacity(run.files.len());
    for file in run.files {
        let cases = match &file.outcome {
            Err(reason) => vec![Case::not_run("file structure", reason)],
            Ok(report) => outcomes(run.contract, report)
                .into_iter()
                .map(|outcome| {
                    let mut details = Vec::new();
                    for problem in &outcome.problems {
                        write_problem(&mut details, "", problem)?;
                    }
                    let kind = outcome.problems.first().map_or("", |problem| problem.rule);
                    Ok(Case {
                        name: outcome.title,
                        result: match outcome.state {
                            State::Failed => CaseResult::Failed { kind },
                            State::Skipped(reason) => CaseResult::Skipped { reason },
                            State::Passed | State::Warned => CaseResult::Passed,
                        },
                        details: String::from_utf8_lossy(&details).into_owned(),
                    })
                })
                .collect::<io::Result<_>>()?,
        };
        suites.push(Suite {
            name: file.name.clone(),
            cases,
        });
    }
    write_suites(out, &suites)
}

fn write_suites(out: &mut dyn Write, suites: &[Suite]) -> io::Result<()> {
    let totals = Totals::of(suites.iter().flat_map(|suite| &suite.cases));
    writeln!(out, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>")?;
    writeln!(out, "<testsuites name=\"sheetguard\"{totals}>")?;
    for suite in suites {
        let name = Safe(&suite.name);
        writeln!(
            out,
            "  <testsuite name=\"{name}\"{}>",
            Totals::of(&suite.cases)
        )?;
        for case in &suite.cases {
            write!(
                out,
                "    <testcase classname=\"{name}\" name=\"{}\"",
                Safe(&case.name)
            )?;
            write_result(out, case)?;
        }
        writeln!(out, "  </testsuite>")?;
    }
    writeln!(out, "</testsuites>")
}

fn write_result(out: &mut dyn Write, case: &Case) -> io::Result<()> {
    let details = case.details.trim_end();
    let mut elements = Vec::new();
    match &case.result {
        CaseResult::Passed => {}
        CaseResult::Failed { kind } => elements.push(format!(
            "<failure message=\"{}\" type=\"{kind}\">{}</failure>",
            Safe(details.lines().next().unwrap_or_default()),
            Safe(details)
        )),
        CaseResult::NotRun { reason } => {
            let reason = Safe(reason);
            elements.push(format!(
                "<error message=\"{reason}\" type=\"not-checked\">{reason}</error>"
            ));
        }
        CaseResult::Skipped { reason } => {
            let reason = Safe(reason);
            elements.push(format!("<skipped message=\"{reason}\">{reason}</skipped>"));
        }
    }
    if !matches!(case.result, CaseResult::Failed { .. }) && !details.is_empty() {
        elements.push(format!("<system-out>{}</system-out>", Safe(details)));
    }
    if elements.is_empty() {
        return writeln!(out, "/>");
    }
    writeln!(out, ">")?;
    for element in elements {
        writeln!(out, "      {element}")?;
    }
    writeln!(out, "    </testcase>")
}

#[derive(Default)]
struct Totals {
    tests: usize,
    failures: usize,
    errors: usize,
    skipped: usize,
}

impl Totals {
    fn of<'a>(cases: impl IntoIterator<Item = &'a Case>) -> Self {
        let mut totals = Self::default();
        for case in cases {
            totals.tests += 1;
            match case.result {
                CaseResult::Passed => {}
                CaseResult::Failed { .. } => totals.failures += 1,
                CaseResult::NotRun { .. } => totals.errors += 1,
                CaseResult::Skipped { .. } => totals.skipped += 1,
            }
        }
        totals
    }
}

impl std::fmt::Display for Totals {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            " tests=\"{}\" failures=\"{}\" errors=\"{}\" skipped=\"{}\"",
            self.tests, self.failures, self.errors, self.skipped
        )
    }
}
