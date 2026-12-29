#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use std::io::{self, BufReader, Read};

use sheetguard::{
    Checker, ColumnProblem, Contract, Encoding, Finding, Input, OpenQuote, Options, Reference,
    Report, Rule, Stop,
};
use support::summary;

const STOCK: &str = r#"
[[column]]
name = "sku"
type = "text"
pattern = '[A-Z]{2}\d{2}'

[[column]]
name = "units"
type = "integer"
min = 0

[[column]]
name = "comment"
type = "text"
required = false
"#;

fn run(contract: &str, input: impl AsRef<[u8]>) -> Report {
    run_with(contract, input, Options::default())
}

fn run_with(contract: &str, input: impl AsRef<[u8]>, options: Options) -> Report {
    checker(contract, options)
        .check(Input::Csv(input.as_ref()))
        .unwrap()
}

fn checker(contract: &str, options: Options) -> Checker {
    let contract = Contract::parse(contract).unwrap();
    Checker::new(contract, options, |reference: &Reference| {
        Err(format!("unexpected reference {}", reference.name()))
    })
    .unwrap()
}

fn with_samples(samples: usize) -> Options {
    Options {
        samples,
        ..Options::default()
    }
}

fn only(report: &Report) -> &Finding {
    match report.findings.as_slice() {
        [finding] => finding,
        other => panic!("expected one finding, got {other:#?}"),
    }
}

#[test]
fn passes_a_file_that_meets_the_contract() {
    let report = run(STOCK, "sku,units,comment\nAB12,5,\nCD34,0,\"two\nlines\"\n");
    assert!(report.passed(), "{report:#?}");
    assert_eq!(report.rows, 2);
}

#[test]
fn locates_failures_by_line_even_after_multiline_cells() {
    let report = run(
        STOCK,
        "sku,units,comment\nAB12,1,\"one\ntwo\nthree\"\n\nab12,-1,x\n\"AB\n12\",x,y\n",
    );
    assert_eq!(
        summary(&report),
        [
            ("sku".into(), Rule::Pattern, vec![6, 7]),
            ("units".into(), Rule::Type, vec![8]),
            ("units".into(), Rule::Range, vec![6]),
        ]
    );
    assert_eq!(report.blank_lines, 1);
}

#[test]
fn counts_every_failure_but_keeps_a_few_samples() {
    let mut input = "sku,units,comment\n".to_owned();
    for _ in 0..1_000 {
        input.push_str("AB12,many,\n");
    }
    let report = run_with(STOCK, &input, with_samples(3));
    let finding = only(&report);
    assert_eq!(finding.count, 1_000);
    assert_eq!(finding.samples.len(), 3);
    assert_eq!(report.errors(), 1_000);

    let report = run_with(STOCK, &input, with_samples(0));
    assert_eq!(only(&report).count, 1_000);
    assert!(!report.passed());
}

#[test]
fn treats_blank_and_null_cells_as_missing_only_where_a_value_is_required() {
    let contract = format!("[file]\nnull_values = [\"NULL\"]\n{STOCK}");
    let report = run(
        &contract,
        "sku,units,comment\n,1,\n  ,2,  \nNULL,3,NULL\nAB12,NULL ,\n",
    );
    assert_eq!(
        summary(&report),
        [
            ("sku".into(), Rule::Required, vec![2, 3, 4]),
            ("units".into(), Rule::Required, vec![5]),
        ]
    );
}

#[test]
fn reports_a_row_of_the_wrong_width_once() {
    let report = run(
        STOCK,
        "sku,units,comment\nbad,bad\nbad,1,2,3\nAB12,\"1\n2\"\n",
    );
    let finding = only(&report);
    assert_eq!(finding.rule, Rule::FieldCount);
    let notes: Vec<_> = finding
        .samples
        .iter()
        .map(|sample| (sample.location.number, sample.note.as_deref().unwrap()))
        .collect();
    assert_eq!(
        notes,
        [
            (2, "2 fields"),
            (3, "4 fields"),
            (4, "2 fields, row runs to line 5")
        ]
    );
}

#[test]
fn does_not_judge_the_value_of_a_badly_quoted_cell() {
    let report = run(STOCK, "sku,units,comment\n\"AB\"12,3\"x,\n");
    let finding = only(&report);
    assert_eq!((finding.rule, finding.count), (Rule::Quoting, 2));
    assert_eq!(
        finding.samples[1].note.as_deref(),
        Some("column 2, units: quote inside an unquoted cell")
    );
}

#[test]
fn reports_misplaced_quotes_in_the_header() {
    let report = run(STOCK, "sku,\"un\"its,comment\nAB12,1,\n");
    let finding = only(&report);
    assert_eq!(
        (finding.rule, finding.samples[0].location.number),
        (Rule::Quoting, 1)
    );
}

#[test]
fn keeps_only_the_start_of_a_huge_value() {
    let report = run(
        STOCK,
        format!("sku,units,comment\n{},1,\n", "\u{e9}".repeat(100_000)),
    );
    let value = only(&report).samples[0].values[0].as_str();
    assert_eq!(value, "\u{e9}".repeat(200));
}

#[test]
fn keeps_what_was_found_before_an_unclosed_quote() {
    let report = run(
        STOCK,
        "sku,units,comment\nAB12,x,\nAB13,2,\"oops\nAB14,3,\n",
    );
    assert_eq!(
        report.stop,
        Some(Stop::UnclosedQuote(OpenQuote { line: 3, column: 3 }))
    );
    assert_eq!(only(&report).rule, Rule::Type);
    assert_eq!(report.rows, 1);
}

#[test]
fn checks_the_remaining_columns_when_the_header_is_wrong() {
    let report = run(STOCK, "sku,Units,comment\nzz,x,\n");
    assert!(matches!(
        report.columns.as_slice(),
        [ColumnProblem::Missing { name, lookalike: Some(found) }]
            if name == "units" && found.name == "Units" && found.position == 2
    ));
    assert_eq!(only(&report).rule, Rule::Pattern);
}

#[test]
fn ignores_the_content_of_allowed_extra_columns() {
    let contract = format!("[file]\nextra_columns = \"allow\"\n{STOCK}");
    let report = run(
        &contract,
        b"sku,internal,units,comment\nAB12,\xFF,1,\n".as_slice(),
    );
    assert!(report.passed(), "{report:#?}");
}

#[test]
fn stops_before_the_rows_when_the_file_cannot_be_the_right_one() {
    let windows = format!("[file]\nencoding = \"windows-1252\"\n{STOCK}");
    let cases: [(&str, &[u8], Stop); 6] = [
        (STOCK, b"", Stop::Empty),
        (STOCK, b"\n\n", Stop::Empty),
        (
            STOCK,
            b"sku;units;comment\nAB12;1;\n",
            Stop::OtherDelimiter {
                found: ';',
                expected: ',',
            },
        ),
        (STOCK, b"id,name\n1,a\n", Stop::NoKnownColumn),
        (STOCK, b"\xFF\xFEs\0k\0", Stop::Utf16(Encoding::Utf8)),
        (
            &windows,
            b"\xEF\xBB\xBFsku,units,comment\n",
            Stop::UnexpectedUtf8(Encoding::Windows1252),
        ),
    ];
    for (contract, input, expected) in cases {
        let report = run(contract, input);
        assert_eq!(report.stop, Some(expected));
        assert!(!report.passed());
        assert_eq!(report.errors(), 1);
    }
}

#[test]
fn refuses_a_file_with_too_few_rows() {
    let header = "sku,units,comment\n";
    let report = run(STOCK, header);
    assert_eq!(report.missing_rows, Some(1));
    assert!(!report.passed());

    let relaxed = format!("[file]\nmin_rows = 0\n{STOCK}");
    assert!(run(&relaxed, header).passed());

    let demanding = format!("[file]\nmin_rows = 2\n{STOCK}");
    assert!(!run(&demanding, format!("{header}AB12,1,\n")).passed());
    assert!(run(&demanding, format!("{header}AB12,1,\nAB13,1,\n")).passed());
}

#[test]
fn reads_the_declared_encoding() {
    let contract = |encoding: &str| {
        format!(
            "[file]\nencoding = \"{encoding}\"\n[[column]]\nname = \"pre\u{e7}o\"\ntype = \"text\"\none_of = [\"S\u{e3}o Jos\u{e9}\"]\n"
        )
    };
    let windows = b"pre\xE7o\nS\xE3o Jos\xE9\n";
    let utf8 = "\u{feff}pre\u{e7}o\nS\u{e3}o Jos\u{e9}\n";
    assert!(run(&contract("windows-1252"), windows).passed());
    assert!(run(&contract("utf-8"), utf8).passed());

    let report = run(STOCK, b"sku,units,comment\nAB12,1,S\xE3o\n");
    let finding = only(&report);
    assert_eq!((finding.rule, finding.count), (Rule::Encoding, 1));
    assert_eq!(
        finding.samples[0].note.as_deref(),
        Some("byte 0xE3 is not valid UTF-8")
    );
}

#[test]
fn shows_a_badly_quoted_cell_in_the_declared_encoding() {
    let contract =
        "[file]\nencoding = \"windows-1252\"\n[[column]]\nname = \"city\"\ntype = \"text\"\n";
    let report = run(contract, b"city\n\"S\xE3o\" Paulo\n");
    assert_eq!(only(&report).samples[0].values, ["S\u{e3}o Paulo"]);
}

#[test]
fn a_long_list_of_accepted_values_is_not_repeated_in_the_report() {
    let contract = |count: usize| {
        let codes: Vec<String> = (0..count).map(|code| format!("\"{code}\"")).collect();
        let codes = codes.join(", ");
        format!("[[column]]\nname = \"code\"\ntype = \"text\"\none_of = [{codes}]\n")
    };
    let first = "0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19";
    for (count, expected) in [
        (20, format!("not one of {first}")),
        (2_000, format!("not one of {first} and 1,980 more")),
    ] {
        let report = run(&contract(count), format!("code\n{}\nx\n", count - 1));
        assert_eq!(only(&report).expectation, expected);
        assert_eq!(only(&report).count, 1);
    }
}

#[test]
fn applies_inclusive_bounds_to_dates_and_times() {
    let contract = r#"
[[column]]
name = "at"
type = "datetime"
format = "DD/MM/YYYY hh:mm"
min = 2026-01-01T08:00:00
max = 2026-01-31T18:30:00
"#;
    let report = run(
        contract,
        "at\n01/01/2026 08:00\n31/01/2026 18:30\n01/01/2026 07:59\n31/01/2026 18:31\n",
    );
    assert_eq!(summary(&report), [("at".into(), Rule::Range, vec![4, 5])]);
    assert_eq!(
        only(&report).expectation,
        "out of range, expected 2026-01-01T08:00:00 to 2026-01-31T18:30:00"
    );
}

#[test]
fn reports_every_rule_a_cell_breaks() {
    let contract = r#"
[[column]]
name = "price"
type = "decimal"
max = 10
max_decimals = 2

[[column]]
name = "code"
type = "text"
max_length = 3
pattern = "[a-z]*"
one_of = ["abc", "xyz"]
"#;
    let report = run(contract, "price,code\n10.005,ABCD\n10.00,abc\n");
    let rules: Vec<_> = report.findings.iter().map(|finding| finding.rule).collect();
    assert_eq!(
        rules,
        [
            Rule::Decimals,
            Rule::Range,
            Rule::Length,
            Rule::Pattern,
            Rule::OneOf
        ]
    );
}

struct FailingDisk<'a>(&'a [u8]);

impl Read for FailingDisk<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self.0.read(buffer)? {
            0 => Err(io::Error::other("disk removed")),
            count => Ok(count),
        }
    }
}

#[test]
fn never_mistakes_a_read_error_for_a_result() {
    let input = BufReader::new(FailingDisk(b"sku,units,comment\nAB12,1,\n"));
    let error = checker(STOCK, Options::default())
        .check(Input::Csv(input))
        .unwrap_err();
    assert_eq!(error.to_string(), "disk removed");
}

#[test]
fn finds_repeated_values_that_do_not_fit_in_memory() {
    let contract = "[[column]]\nname = \"id\"\ntype = \"integer\"\nunique = true\n";
    let last = 40_000;
    let mut rows = vec!["id".to_owned()];
    rows.extend((2..=last).map(|line| match line % 5_000 {
        0 => format!("+{}", line / 5_000 * 111),
        _ => line.to_string(),
    }));
    let file = rows.join("\n");
    for (samples, expected) in [
        (3, vec![5_000, 10_000, 15_000]),
        (10, (1..=8).map(|time| time * 5_000).collect()),
    ] {
        let check = |key_memory| {
            let options = Options {
                key_memory,
                ..with_samples(samples)
            };
            run_with(contract, &file, options)
        };
        let report = check(usize::MAX);
        assert_eq!(summary(&report), [("id".into(), Rule::Unique, expected)]);
        assert_eq!(only(&report).count, 8);
        assert_eq!(only(&report).samples[1].values, ["+222"]);
        assert_eq!(check(0), report);
    }
}
