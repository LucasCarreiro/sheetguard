#![allow(clippy::unwrap_used)]

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

const CONTRACT: &str = "examples/sales.toml";
const GOOD: &str = "examples/sales_ok.csv";
const BROKEN: &str = "examples/sales_broken.csv";

fn sheetguard(args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sheetguard"));
    command.current_dir(env!("CARGO_MANIFEST_DIR")).args(args);
    command
}

fn run(args: &[&str]) -> Output {
    sheetguard(args).output().unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

fn temporary(name: &str, content: &str) -> String {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, content).unwrap();
    path.to_str().unwrap().to_owned()
}

#[test]
fn exit_status_tells_a_bad_file_from_a_failed_check() {
    let status = |files: &[&str]| {
        run(&[&["check", "-c", CONTRACT], files].concat())
            .status
            .code()
    };
    assert_eq!(status(&[GOOD]), Some(0));
    assert_eq!(status(&[BROKEN]), Some(1));
    assert_eq!(status(&["examples/absent.csv"]), Some(2));
    assert_eq!(status(&[GOOD, BROKEN]), Some(1));
    assert_eq!(status(&["examples/absent.csv", BROKEN]), Some(2));
}

#[test]
fn an_unreadable_file_does_not_hide_the_others() {
    let output = run(&["check", "-c", CONTRACT, "examples/absent.csv", BROKEN]);
    assert!(stderr(&output).starts_with("error: examples/absent.csv: "));
    assert!(stdout(&output).contains("FAIL  examples/sales_broken.csv"));
}

#[test]
fn a_mistake_in_the_contract_is_shown_with_its_line() {
    let contract = temporary(
        "mistake.toml",
        "[[column]]\nname = \"sold_on\"\ntype = \"date\"\nformat = \"DD/MM/YY\"\n",
    );
    let output = run(&["check", "-c", &contract, GOOD]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
    assert!(
        stderr(&output).contains("line 4: column `sold_on`: `YY` is not a date part"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn reads_standard_input() {
    let mut child = sheetguard(&["check", "-c", CONTRACT, "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let input = std::fs::read(GOOD).unwrap();
    child.stdin.take().unwrap().write_all(&input).unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout(&output).starts_with("PASS  standard input\n"));
}

#[test]
fn limits_the_samples_on_request() {
    let output = run(&["check", "-c", CONTRACT, "--samples", "1", BROKEN]);
    let text = stdout(&output);
    assert!(text.contains(
        "  not a date in DD/MM/YYYY: 2 cells\n    line 3  \"03/14/2026\"  month 14 does not exist, day and month look swapped\n    and 1 more\n"
    ), "{text}");
}

#[test]
fn keeps_the_verdict_when_nobody_reads_the_output() {
    let mut child = sheetguard(&["check", "-c", CONTRACT, BROKEN])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stderr(&output), "");
}

#[test]
fn the_readme_shows_real_output() {
    let readme = std::fs::read_to_string("README.md").unwrap();
    for file in [GOOD, BROKEN] {
        let command = format!("sheetguard check --contract {CONTRACT} {file}");
        let output = run(&["check", "--contract", CONTRACT, file]);
        let shown = format!("$ {command}\n{}", stdout(&output));
        assert!(
            readme.contains(&shown),
            "README.md should contain:\n{shown}"
        );
    }
    let contract = std::fs::read_to_string(CONTRACT).unwrap();
    assert!(
        readme.contains(&contract),
        "README.md should show {CONTRACT}"
    );
}
