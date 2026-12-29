#![allow(clippy::unwrap_used, clippy::panic)]

use std::num::NonZeroUsize;

use roxmltree::{Document, Node};
use serde_json::{Value, json};
use sheetguard::{
    CheckRun, CheckedFile, Checker, CompareRun, Comparer, Contract, Format, Input, KeySet, Options,
    Reference,
};

const CONTRACT: &str = r#"
[[column]]
name = "id"
type = "integer"
unique = true

[[column]]
name = "city"
type = "text"
one_of = ["Rome", "Oslo"]

[[column]]
name = "note"
type = "text"
required = false
max_length = 5
severity = "warning"

[[rule]]
when = "id > 5"
check = "note is not empty"
message = "large orders need a note"
"#;

const GOOD: &str = "id,city,note\n1,Rome,\n2,Oslo,ok\n";
const HOSTILE: &str = "id,city,note\n1,<script>alert('1')</script>,\"]]> & \u{1b}[31m\u{ffff}\"\n";

fn check(files: &[(&str, &str)], format: Format) -> String {
    let contract = Contract::parse(CONTRACT).unwrap();
    let none = |_: &Reference| Err::<KeySet, _>("no reference expected");
    let checker = Checker::new(contract.clone(), Options::default(), none).unwrap();
    let mut files: Vec<CheckedFile> = files
        .iter()
        .map(|(name, content)| CheckedFile {
            name: (*name).to_owned(),
            outcome: Ok(checker.check(Input::Csv(content.as_bytes())).unwrap()),
        })
        .collect();
    files.push(CheckedFile {
        name: "gone.csv".into(),
        outcome: Err("no such <file>".into()),
    });
    let run = CheckRun {
        contract: &contract,
        contract_name: "orders.toml",
        files: &files,
    };
    let mut out = Vec::new();
    run.write(format, &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

fn compare(previous: &str, current: &str, format: Format) -> String {
    let contract = Contract::parse(CONTRACT).unwrap();
    let comparer = Comparer::new(&contract, NonZeroUsize::MIN);
    let read = |file: &str| comparer.read(Input::Csv(file.as_bytes())).unwrap();
    let drift = comparer.compare(&read(previous), &read(current));
    let run = CompareRun {
        contract_name: "orders.toml",
        previous_name: "monday.csv",
        current_name: "tuesday.csv",
        outcome: Ok(&drift),
    };
    let mut out = Vec::new();
    run.write(format, &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

fn orders(rows: usize, city: &str, note: &str) -> String {
    let rows = (0..rows).map(|id| format!("{id},{city},{note}\n"));
    format!("id,city,note\n{}", rows.collect::<String>())
}

fn cases<'a, 'input>(document: &'a Document<'input>, file: &str) -> Vec<(&'a str, &'a str)> {
    let suite = document
        .descendants()
        .find(|node| node.has_tag_name("testsuite") && node.attribute("name") == Some(file));
    let cases = suite.unwrap().children().filter(Node::is_element);
    cases
        .map(|case| {
            let result = case.children().find(Node::is_element);
            let result = result.map_or("passed", |result| result.tag_name().name());
            (case.attribute("name").unwrap(), result)
        })
        .collect()
}

#[test]
fn json_has_the_same_facts_as_the_text() {
    let file = "id,city,note\n1,Paris,\n1,Rome,too long\n\n7,Oslo,\nx\n";
    let run: Value = serde_json::from_str(&check(&[("a.csv", file)], Format::Json)).unwrap();
    assert_eq!(
        run,
        json!({
            "version": 1,
            "contract": "orders.toml",
            "status": "not-checked",
            "files": [
                {
                    "file": "a.csv",
                    "status": "failed",
                    "rows": 4,
                    "blank_lines": 1,
                    "errors": 4,
                    "warnings": 1,
                    "problems": [
                        {
                            "rule": "field-count",
                            "severity": "error",
                            "columns": [],
                            "message": "wrong number of fields, the header has 3",
                            "count": 1,
                            "samples": [{ "line": 6, "values": [], "note": "1 field" }]
                        },
                        {
                            "rule": "unique",
                            "severity": "error",
                            "columns": ["id"],
                            "position": 1,
                            "message": "repeated, but must be unique",
                            "count": 1,
                            "samples": [
                                { "line": 3, "values": ["1"], "note": "first seen in line 2" }
                            ]
                        },
                        {
                            "rule": "one-of",
                            "severity": "error",
                            "columns": ["city"],
                            "position": 2,
                            "message": "not one of Rome, Oslo",
                            "count": 1,
                            "samples": [{ "line": 2, "values": ["Paris"] }]
                        },
                        {
                            "rule": "length",
                            "severity": "warning",
                            "columns": ["note"],
                            "position": 3,
                            "message": "wrong length, expected at most 5 characters",
                            "count": 1,
                            "samples": [{ "line": 3, "values": ["too long"], "note": "8 characters" }]
                        },
                        {
                            "rule": "condition",
                            "severity": "error",
                            "columns": ["note", "id"],
                            "message": "large orders need a note",
                            "count": 1,
                            "samples": [{ "line": 5, "values": ["", "7"] }]
                        }
                    ]
                },
                { "file": "gone.csv", "status": "not-checked", "reason": "no such <file>" }
            ]
        })
    );
}

#[test]
fn junit_has_the_same_tests_for_a_good_and_a_bad_file() {
    let bad = "id,city,note\n1,Paris,too long\n1,Rome,\n";
    let report = check(&[("good.csv", GOOD), ("bad.csv", bad)], Format::Junit);
    let document = Document::parse(&report).unwrap();
    let rule = "note is not empty when id > 5";
    assert_eq!(
        cases(&document, "good.csv"),
        [
            ("file structure", "passed"),
            ("id", "passed"),
            ("city", "passed"),
            ("note", "passed"),
            ("id never repeats", "passed"),
            (rule, "passed"),
        ]
    );
    assert_eq!(
        cases(&document, "bad.csv"),
        [
            ("file structure", "passed"),
            ("id", "passed"),
            ("city", "failure"),
            ("note", "system-out"),
            ("id never repeats", "failure"),
            (rule, "passed"),
        ]
    );
    assert_eq!(cases(&document, "gone.csv"), [("file structure", "error")]);
    let totals = ["tests", "failures", "errors", "skipped"]
        .map(|name| document.root_element().attribute(name).unwrap());
    assert_eq!(totals, ["13", "2", "1", "0"]);
}

#[test]
fn junit_never_passes_what_was_not_checked() {
    let without_note = "id,city\n1,Rome\n";
    let cut = "id,city,note\n1,Paris,\n2,Rome,\"ok\n";
    let report = check(
        &[("short.csv", without_note), ("cut.csv", cut)],
        Format::Junit,
    );
    let document = Document::parse(&report).unwrap();
    let rule = "note is not empty when id > 5";
    assert_eq!(
        cases(&document, "short.csv"),
        [
            ("file structure", "failure"),
            ("id", "passed"),
            ("city", "passed"),
            ("note", "skipped"),
            ("id never repeats", "passed"),
            (rule, "skipped"),
        ]
    );
    assert_eq!(
        cases(&document, "cut.csv"),
        [
            ("file structure", "failure"),
            ("id", "skipped"),
            ("city", "failure"),
            ("note", "skipped"),
            ("id never repeats", "skipped"),
            (rule, "skipped"),
        ]
    );
}

#[test]
fn values_from_a_file_cannot_become_markup() {
    let report = check(&[("<b>.csv", HOSTILE)], Format::Junit);
    let document = Document::parse(&report).unwrap();
    let failure = document
        .descendants()
        .find(|node| node.has_tag_name("failure"))
        .unwrap();
    let text = "not one of Rome, Oslo: 1 cell\n  line 2  \"<script>alert('1')</script>\"";
    assert_eq!(failure.text(), Some(text));
    assert!(report.contains("]]&gt; &amp; \\u{1b}[31m\u{fffd}"));

    for page in [
        check(&[("<b>.csv", HOSTILE)], Format::Html),
        compare(
            &orders(90, "Rome", ""),
            &orders(90, "<script>", "<b>"),
            Format::Html,
        ),
    ] {
        assert!(page.contains("&lt;script&gt;"));
        for markup in ["<script", "<b>", "\u{1b}"] {
            assert!(!page.contains(markup), "{markup}");
        }
        assert!(page.contains("content=\"default-src 'none'; style-src 'unsafe-inline'\""));
    }
}

#[test]
fn the_text_shows_what_a_terminal_would_hide_or_obey() {
    let file = "id,city,note\n1,Oslo\u{200b},\n2,\u{202e}Rome,\n";
    let text = check(&[("\u{1b}[2K.csv", file)], Format::Text);
    assert!(text.starts_with("FAIL  \\u{1b}[2K.csv\n"), "{text}");
    assert!(text.contains("\"Oslo\\u{200b}\""), "{text}");
    assert!(text.contains("\"\\u{202e}Rome\""), "{text}");
}

#[test]
fn a_comparison_has_the_same_changes_in_every_format() {
    let previous = orders(90, "Rome", "");
    let current = orders(90, "Oslo", "");
    let run: Value = serde_json::from_str(&compare(&previous, &current, Format::Json)).unwrap();
    assert_eq!(run["status"], "changed");
    assert_eq!(run["previous"], json!({ "file": "monday.csv", "rows": 90 }));
    let value = |value, previous, current| json!([{ "value": value, "previous": previous, "current": current }]);
    assert_eq!(
        run["changes"],
        json!([
            {
                "rule": "gone-values",
                "column": "city",
                "message": "no longer there: 1 value",
                "values": value("Rome", 90, 0)
            },
            {
                "rule": "new-values",
                "column": "city",
                "message": "not seen before: 1 value",
                "values": value("Oslo", 0, 90)
            }
        ])
    );
    assert_eq!(
        run["columns"][0]["current"],
        json!({
            "position": 1, "cells": 90, "empty": 0, "unreadable": 0, "different_values": 90,
            "min": "0", "median": "44", "mean": "44.5", "max": "89"
        })
    );

    let report = compare(&previous, &current, Format::Junit);
    let document = Document::parse(&report).unwrap();
    assert_eq!(
        cases(&document, "tuesday.csv"),
        [
            ("rows", "passed"),
            ("id", "passed"),
            ("city", "failure"),
            ("note", "passed")
        ]
    );

    let text = compare(&previous, &current, Format::Text);
    assert_eq!(
        text,
        "DRIFT  tuesday.csv
       compared with monday.csv by orders.toml, 2 changes found

city (column 2)
  no longer there: 1 value
    \"Rome\"  all before, none now
  not seen before: 1 value
    \"Oslo\"  none before, all now
"
    );
}
