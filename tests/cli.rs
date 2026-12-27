#![allow(clippy::unwrap_used)]

use std::io::{ErrorKind, Write};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

const CONTRACT: &str = "examples/sales.toml";
const GOOD: &str = "examples/sales_ok.csv";
const BROKEN: &str = "examples/sales_broken.csv";
const ORDERS_CONTRACT: &str = "examples/orders.toml";
const ORDERS: &str = "examples/orders.csv";
const STOCK_CONTRACT: &str = "examples/stock.toml";
const STOCK: &str = "examples/stock.parquet";
const SHIPMENTS: &str = "examples/shipments.csv";
const RECEIPTS_CONTRACT: &str = "examples/receipts.toml";
const RECEIPTS: &str = "examples/receipts_july_06.csv";
const LATER_RECEIPTS: &str = "examples/receipts_july_13.csv";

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

fn run_with_input(args: &[&str], input: &str) -> Output {
    let mut child = sheetguard(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let input = std::fs::read(input).unwrap();
    let written = child.stdin.take().unwrap().write_all(&input);
    if let Err(error) = written {
        assert_eq!(error.kind(), ErrorKind::BrokenPipe);
    }
    child.wait_with_output().unwrap()
}

#[test]
fn reads_csv_from_standard_input() {
    let output = run_with_input(&["check", "-c", CONTRACT, "-"], GOOD);
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout(&output).starts_with("PASS  standard input\n"));

    let output = run_with_input(&["infer", "-"], SHIPMENTS);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), stdout(&run(&["infer", SHIPMENTS])));
}

#[test]
fn asks_for_a_file_when_parquet_comes_from_standard_input() {
    for args in [&["check", "-c", STOCK_CONTRACT, "-"][..], &["infer", "-"]] {
        let output = run_with_input(args, STOCK);
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(
            stderr(&output),
            "error: standard input: Parquet is read from the end, so it needs a file and not a stream\n"
        );
    }
}

#[test]
fn recognizes_parquet_by_content_and_not_by_name() {
    let renamed = temporary("renamed.csv", "");
    std::fs::copy(STOCK, &renamed).unwrap();
    let output = run(&["check", "-c", STOCK_CONTRACT, &renamed]);
    let expected = stdout(&run(&["check", "-c", STOCK_CONTRACT, STOCK]));
    assert_eq!(stdout(&output), expected.replace(STOCK, &renamed));
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn writes_a_contract_that_can_be_used_right_away() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let contract = folder.join("inferred.toml");
    let _ = std::fs::remove_file(&contract);
    let contract = contract.to_str().unwrap();
    let output = run(&["infer", SHIPMENTS, "--output", contract]);
    assert_eq!(
        (output.status.code(), stdout(&output)),
        (Some(0), "".into())
    );
    let output = run(&["check", "-c", contract, SHIPMENTS]);
    assert_eq!(output.status.code(), Some(0), "{}", stdout(&output));

    let written = std::fs::read_to_string(contract).unwrap();
    let output = run(&["infer", GOOD, "--output", contract]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).starts_with(&format!("error: {contract}: ")));
    assert_eq!(std::fs::read_to_string(contract).unwrap(), written);
}

#[test]
fn does_not_write_a_contract_from_a_broken_file() {
    let output = run(&["infer", BROKEN]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
    assert_eq!(
        stderr(&output),
        "error: examples/sales_broken.csv: line 8, column 8: text after the closing quote\n"
    );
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
fn reads_a_reference_next_to_the_contract_or_from_the_command_line() {
    let output = run(&["check", "-c", ORDERS_CONTRACT, ORDERS]);
    assert!(stdout(&output).contains("not found in stores (store_id): 1 cell"));

    let stores = temporary("more_stores.csv", "store_id,city\n7,A\n12,B\n31,C\n99,D\n");
    let given = format!("stores={stores}");
    let output = run(&[
        "check",
        "-c",
        ORDERS_CONTRACT,
        "--reference",
        &given,
        ORDERS,
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(!stdout(&output).contains("not found in stores"));
}

#[test]
fn does_not_judge_a_file_without_a_usable_reference() {
    let broken = temporary("broken_stores.csv", "store_id,city\n7,A\n7,B\n");
    let broken = format!("stores={broken}");
    for (references, expected) in [
        (vec!["stores=absent.csv"], "error: absent.csv: "),
        (
            vec!["shops=examples/stores.csv"],
            "error: the contract has no reference called `shops`",
        ),
        (
            vec!["stores=a.csv", "stores=b.csv"],
            "error: reference `stores` was given more than one file",
        ),
        (vec![&broken], "cannot be used as reference `stores`"),
        (vec!["stores.csv"], "expected NAME=FILE"),
    ] {
        let mut args = vec!["check", "-c", ORDERS_CONTRACT, ORDERS];
        for reference in &references {
            args.extend(["--reference", reference]);
        }
        let output = run(&args);
        assert_eq!(output.status.code(), Some(2), "{references:?}");
        assert_eq!(stdout(&output), "", "{references:?}");
        let error = stderr(&output);
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn asks_for_the_file_of_a_reference_that_has_none() {
    let contract = std::fs::read_to_string(ORDERS_CONTRACT)
        .unwrap()
        .replace("file = \"stores.csv\"\n", "");
    let contract = temporary("orders_without_file.toml", &contract);
    let output = run(&["check", "-c", &contract, ORDERS]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        stderr(&output),
        "error: reference `stores` has no file, add --reference stores=FILE\n"
    );
}

#[test]
fn strict_turns_warnings_into_failures() {
    let contract = temporary(
        "warning.toml",
        "[[column]]\nname = \"id\"\ntype = \"integer\"\nmax = 9\nseverity = \"warning\"\n",
    );
    let file = temporary("warning.csv", "id\n10\n");
    let output = run(&["check", "-c", &contract, &file]);
    assert_eq!(output.status.code(), Some(0));
    let text = stdout(&output);
    assert!(text.starts_with("WARN  "), "{text}");
    assert!(text.contains(", 1 warning found\n"), "{text}");
    assert!(
        text.contains("  warning: out of range, expected at most 9: 1 cell\n"),
        "{text}"
    );

    let output = run(&["check", "--strict", "-c", &contract, &file]);
    assert_eq!(output.status.code(), Some(1));
    let text = stdout(&output);
    assert!(
        text.starts_with("FAIL  ") && !text.contains("warning:"),
        "{text}"
    );
}

#[test]
fn threads_and_memory_do_not_change_the_output() {
    let expected = stdout(&run(&["check", "-c", ORDERS_CONTRACT, ORDERS]));
    let options = ["--threads", "3", "--key-memory", "0"];
    let output = run(&[&["check", "-c", ORDERS_CONTRACT, ORDERS], &options[..]].concat());
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), expected);

    let output = run(&["check", "-c", ORDERS_CONTRACT, ORDERS, "--threads", "0"]);
    assert_eq!(output.status.code(), Some(2));
}

#[cfg(unix)]
#[test]
fn a_check_without_room_for_its_keys_is_not_a_verdict() {
    let contract = temporary(
        "many_keys.toml",
        "[[column]]\nname = \"id\"\ntype = \"integer\"\nunique = true\n",
    );
    let ids: Vec<String> = (0..5_000).map(|id| id.to_string()).collect();
    let file = temporary("many_keys.csv", &format!("id\n{}\n", ids.join("\n")));
    let args = ["check", "-c", &contract, &file, "--key-memory", "0"];
    assert_eq!(run(&args).status.code(), Some(0));

    let output = sheetguard(&args)
        .env("TMPDIR", "/no/such/folder")
        .output()
        .unwrap();
    assert_eq!(
        (output.status.code(), stdout(&output)),
        (Some(2), "".into())
    );
    let message = stderr(&output);
    let expected = format!("error: {file}: could not keep the keys in a temporary file: ");
    assert!(message.starts_with(&expected), "{message}");
}

#[test]
fn writes_reports_next_to_the_text() {
    let paths = ["report.json", "report.xml", "report.html"].map(|name| temporary(name, "old"));
    let [json, junit, html] = &paths;
    let plain = run(&["check", "-c", CONTRACT, BROKEN]);
    let args = [
        "check", "-c", CONTRACT, BROKEN, "-o", json, "-o", junit, "-o", html,
    ];
    let output = run(&args);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(stdout(&output), stdout(&plain));
    for (path, format) in paths.iter().zip(["json", "junit", "html"]) {
        let printed = run(&["check", "-c", CONTRACT, BROKEN, "--format", format]);
        assert_eq!(printed.status.code(), Some(1));
        assert_eq!(stdout(&printed), std::fs::read_to_string(path).unwrap());
    }
}

#[test]
fn a_report_never_replaces_a_data_file() {
    let data = temporary("data.csv", "id\n1\n");
    let output = run(&["check", "-c", CONTRACT, GOOD, "--output", &data]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("the name must end in .json, .xml or .html"));
    assert_eq!(std::fs::read_to_string(&data).unwrap(), "id\n1\n");

    let report = temporary("twice.json", "");
    let output = run(&["check", "-c", CONTRACT, GOOD, "-o", &report, "-o", &report]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("more than one report"));
}

#[test]
fn an_old_report_is_not_taken_for_a_new_one() {
    let report = temporary("old.xml", "<testsuites/>");
    let output = run(&["check", "-c", "absent.toml", GOOD, "-o", &report]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(std::fs::read_to_string(&report).unwrap(), "");

    let output = run(&["check", "-c", CONTRACT, "absent.csv", "-o", &report]);
    assert_eq!(output.status.code(), Some(2));
    let written = std::fs::read_to_string(&report).unwrap();
    assert!(written.contains("errors=\"1\""), "{written}");
}

#[test]
fn compares_two_deliveries() {
    let compare = |previous: &str, current: &str| {
        run(&["compare", "-c", RECEIPTS_CONTRACT, previous, current])
    };
    for receipts in [RECEIPTS, LATER_RECEIPTS] {
        let output = run(&["check", "-c", RECEIPTS_CONTRACT, receipts]);
        assert_eq!(output.status.code(), Some(0));
    }
    assert_eq!(compare(RECEIPTS, LATER_RECEIPTS).status.code(), Some(1));
    let output = compare(RECEIPTS, RECEIPTS);
    assert_eq!(output.status.code(), Some(1));
    assert!(stdout(&output).contains("the file may have been sent twice"));

    let receipts = std::fs::read_to_string(RECEIPTS).unwrap();
    let next_day = temporary(
        "next_day.csv",
        &receipts.replace("2026-07-06", "2026-07-07"),
    );
    let output = compare(RECEIPTS, &next_day);
    assert_eq!(output.status.code(), Some(0));
    let expected =
        format!("STABLE  {next_day}\n        compared with {RECEIPTS} by {RECEIPTS_CONTRACT}\n");
    assert_eq!(stdout(&output), expected);

    let args = ["compare", "-c", RECEIPTS_CONTRACT, "-", LATER_RECEIPTS];
    let output = run_with_input(&args, RECEIPTS);
    let expected = stdout(&compare(RECEIPTS, LATER_RECEIPTS));
    assert_eq!(
        stdout(&output),
        expected.replace(RECEIPTS, "standard input")
    );
}

#[test]
fn a_comparison_that_did_not_happen_is_not_a_result() {
    let report = temporary("not_compared.xml", "");
    let cut = temporary("cut.csv", "receipt,sold_at,store\n\"R-000001,");
    for (file, reason) in [
        ("absent.csv", "absent.csv: "),
        (cut.as_str(), "cannot be compared: the quote opened at"),
    ] {
        let args = [
            "compare",
            "-c",
            RECEIPTS_CONTRACT,
            RECEIPTS,
            file,
            "-o",
            &report,
        ];
        let output = run(&args);
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(stdout(&output), "");
        assert!(stderr(&output).contains(reason), "{}", stderr(&output));
        let written = std::fs::read_to_string(&report).unwrap();
        assert!(written.contains("<error message="), "{written}");
    }
    let output = run(&["compare", "-c", RECEIPTS_CONTRACT, "-", "-"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("only one of the files"));
}

#[test]
fn the_guide_to_the_reports_shows_real_output() {
    let guide = std::fs::read_to_string("docs/reports.md").unwrap();
    let outputs = [
        run(&["check", "-c", ORDERS_CONTRACT, ORDERS, "-f", "json"]),
        run(&["check", "-c", ORDERS_CONTRACT, ORDERS, "-f", "junit"]),
        run(&[
            "compare",
            "-c",
            RECEIPTS_CONTRACT,
            RECEIPTS,
            LATER_RECEIPTS,
            "-f",
            "json",
        ]),
    ]
    .map(|output| stdout(&output));
    let blocks = guide.split("```").skip(1).step_by(2);
    let shown: Vec<&str> = blocks
        .filter_map(|block| block.strip_prefix("json\n").or(block.strip_prefix("xml\n")))
        .collect();
    assert!(shown.len() >= 3);
    for block in shown {
        assert!(
            outputs.iter().any(|output| output.contains(block)),
            "nothing prints this:\n{block}"
        );
    }
}

#[test]
fn the_readme_shows_real_output() {
    let readme = std::fs::read_to_string("README.md").unwrap();
    for (contract, file) in [
        (CONTRACT, GOOD),
        (CONTRACT, BROKEN),
        (ORDERS_CONTRACT, ORDERS),
        (STOCK_CONTRACT, STOCK),
    ] {
        let command = format!("sheetguard check --contract {contract} {file}");
        let output = run(&["check", "--contract", contract, file]);
        let shown = format!("$ {command}\n{}", stdout(&output));
        assert!(
            readme.contains(&shown),
            "README.md should contain:\n{shown}"
        );
    }
    let args = [
        "compare",
        "--contract",
        RECEIPTS_CONTRACT,
        RECEIPTS,
        LATER_RECEIPTS,
    ];
    let shown = format!("$ sheetguard {}\n{}", args.join(" "), stdout(&run(&args)));
    assert!(
        readme.contains(&shown),
        "README.md should contain:\n{shown}"
    );
    let draft = stdout(&run(&["infer", SHIPMENTS]));
    let shown = format!("$ sheetguard infer {SHIPMENTS}\n{draft}");
    assert!(
        readme.contains(&shown),
        "README.md should contain:\n{shown}"
    );
    let sales = std::fs::read_to_string(CONTRACT).unwrap();
    assert!(readme.contains(&sales), "README.md should show {CONTRACT}");

    let orders = std::fs::read_to_string(ORDERS_CONTRACT).unwrap();
    let (_, across) = orders.split_once("[[unique]]").unwrap();
    assert!(
        readme.contains(&format!("[[unique]]{across}")),
        "README.md should show the end of {ORDERS_CONTRACT}"
    );
}
