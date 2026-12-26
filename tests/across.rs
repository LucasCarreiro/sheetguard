#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use sheetguard::{
    Checker, Contract, Input, KeySet, Options, ReferenceError, Report, Rule, Severity,
};
use support::summary;

const SALES: &str = r#"
[file]
decimal_separator = ","
null_values = ["NULL"]

[[column]]
name = "sale"
type = "text"

[[column]]
name = "store"
type = "decimal"
required = false

[[column]]
name = "sold"
type = "date"
format = "DD/MM/YYYY"

[[column]]
name = "sent"
type = "date"
format = "DD/MM/YYYY"
required = false
"#;

const STORES: &str = r#"
[[column]]
name = "id"
type = "integer"

[[column]]
name = "city"
type = "text"
"#;

fn check(rules: &str, rows: &str) -> Report {
    check_with(rules, rows, Options::default())
}

fn check_with(rules: &str, rows: &str, options: Options) -> Report {
    let contract = Contract::parse(&format!("{SALES}\n{rules}")).unwrap();
    let checker = Checker::new(contract, options, |_| Err("no reference expected")).unwrap();
    let input = format!("sale,store,sold,sent\n{rows}");
    checker.check(Input::Csv(input.as_bytes())).unwrap()
}

fn store_reference(key: &str, contract: &str, file: &str) -> Result<Checker, ReferenceError> {
    let sales = format!(
        "{SALES}\n[[reference]]\nname = \"stores\"\ncolumns = [\"store\"]\nkey = [\"{key}\"]\ncontract = \"stores.toml\"\n"
    );
    let stores = Contract::parse(contract).unwrap();
    Checker::new(
        Contract::parse(&sales).unwrap(),
        Options::default(),
        |reference| {
            KeySet::read(
                Input::Csv(file.as_bytes()),
                &stores,
                reference,
                Options::default(),
            )
        },
    )
}

fn notes(report: &Report) -> Vec<&str> {
    report
        .findings
        .iter()
        .flat_map(|finding| &finding.samples)
        .filter_map(|sample| sample.note.as_deref())
        .collect()
}

#[test]
fn compares_keys_by_value_and_names_the_first_line() {
    let report = check(
        "[[unique]]\ncolumns = [\"store\"]",
        "a,\"7,50\",01/01/2026,\nb,8,01/01/2026,\nc,\"7,5\",01/01/2026,\nd,\"+07,500\",01/01/2026,\n",
    );
    assert_eq!(
        summary(&report),
        [("store".into(), Rule::Unique, vec![4, 5])]
    );
    assert_eq!(
        notes(&report),
        ["first seen in line 2", "first seen in line 2"]
    );
}

#[test]
fn never_confuses_different_combinations_of_values() {
    let contract = r#"
[[column]]
name = "a"
type = "text"

[[column]]
name = "b"
type = "text"

[[unique]]
columns = ["a", "b"]
"#;
    let checker = Checker::new(
        Contract::parse(contract).unwrap(),
        Options::default(),
        |_| Err("no reference expected"),
    )
    .unwrap();
    let report = checker
        .check(Input::Csv(
            &b"a,b\nxy,z\nx,yz\nxyz,x\nXY,z\nxy,z \nxy,z\n"[..],
        ))
        .unwrap();
    assert_eq!(summary(&report), [("a+b".into(), Rule::Unique, vec![7])]);
}

#[test]
fn leaves_empty_and_unreadable_cells_out_of_keys() {
    let report = check(
        "[[unique]]\ncolumns = [\"store\"]\n[[unique]]\ncolumns = [\"store\", \"sale\"]",
        "a,,01/01/2026,\na,NULL,01/01/2026,\na,x,01/01/2026,\na,x,01/01/2026,\na,1,2,01/01/2026,\na,1,01/01/2026,\n",
    );
    assert_eq!(
        summary(&report),
        [
            ("rows".into(), Rule::FieldCount, vec![6]),
            ("store".into(), Rule::Type, vec![4, 5]),
        ]
    );
}

#[test]
fn starts_every_file_with_no_keys() {
    let contract = Contract::parse(&format!("{SALES}\n[[unique]]\ncolumns = [\"sale\"]")).unwrap();
    let checker = Checker::new(contract, Options::default(), |_| Err("no reference")).unwrap();
    for _ in 0..2 {
        let report = checker
            .check(Input::Csv(&b"sale,store,sold,sent\na,1,01/01/2026,\n"[..]))
            .unwrap();
        assert!(report.passed(), "{report:#?}");
    }
}

#[test]
fn finds_values_that_the_other_file_does_not_have() {
    let checker = store_reference("id", STORES, "id,city\n7,Riverton\n12,Oakdale\n").unwrap();
    let report = checker
        .check(Input::Csv(&b"sale,store,sold,sent\na,\"7,0\",01/01/2026,\nb,99,01/01/2026,\nc,,01/01/2026,\nd,x,01/01/2026,\n"[..]))
        .unwrap();
    assert_eq!(
        summary(&report),
        [
            ("store".into(), Rule::Type, vec![5]),
            ("store".into(), Rule::Reference, vec![3]),
        ]
    );
    assert_eq!(report.findings[1].expectation, "not found in stores (id)");
}

#[test]
fn refuses_a_reference_that_would_give_false_failures() {
    let file = "id,city\n7,Riverton\n";
    let error = store_reference("ids", STORES, file).unwrap_err();
    assert_eq!(error.to_string(), "there is no column `ids`");
    let error = store_reference("city", STORES, file).unwrap_err();
    assert_eq!(
        error.to_string(),
        "column `city` is text, but it is compared with a number"
    );
    for broken in [
        "id,city\n7,Riverton\nx,Oakdale\n",
        "id,city\n7\n",
        "id\n7\n",
        "",
    ] {
        let error = store_reference("id", STORES, broken).unwrap_err();
        assert!(matches!(error, ReferenceError::Broken), "{broken:?}");
    }
}

#[test]
fn accepts_a_reference_that_only_has_warnings() {
    let stores = format!("{STORES}\nseverity = \"warning\"\nmax_length = 3\n");
    assert!(store_reference("id", &stores, "id,city\n7,Riverton\n").is_ok());
}

#[test]
fn checks_a_file_against_itself() {
    let contract = r#"
[[column]]
name = "id"
type = "integer"

[[column]]
name = "manager"
type = "integer"
required = false

[[reference]]
name = "people"
columns = ["manager"]
key = ["id"]
contract = "people.toml"
"#;
    let people = "id,manager\n1,3\n2,9\n3,\n";
    let contract = Contract::parse(contract).unwrap();
    let checker = Checker::new(contract.clone(), Options::default(), |reference| {
        KeySet::read(
            Input::Csv(people.as_bytes()),
            &contract,
            reference,
            Options::default(),
        )
    })
    .unwrap();
    let report = checker.check(Input::Csv(people.as_bytes())).unwrap();
    assert_eq!(
        summary(&report),
        [("manager".into(), Rule::Reference, vec![3])]
    );
}

const SENT_AFTER_SALE: &str = "[[rule]]\ncheck = \"sent >= sold\"";

#[test]
fn compares_columns_and_shows_both_values() {
    let report = check(
        SENT_AFTER_SALE,
        "a,1,02/01/2026,02/01/2026\nb,1,02/01/2026,31/12/2025\n",
    );
    assert_eq!(
        summary(&report),
        [("sent+sold".into(), Rule::Condition, vec![3])]
    );
    let finding = &report.findings[0];
    assert_eq!(finding.expectation, "breaks the rule sent >= sold");
    assert_eq!(finding.samples[0].values, ["31/12/2025", "02/01/2026"]);
}

#[test]
fn does_not_blame_a_rule_for_empty_or_unreadable_cells() {
    let report = check(
        SENT_AFTER_SALE,
        "a,1,02/01/2026,\nb,1,02/01/2026,1/1/2026\nc,1,,01/01/2026\n",
    );
    assert_eq!(
        summary(&report),
        [
            ("sold".into(), Rule::Required, vec![4]),
            ("sent".into(), Rule::Type, vec![3]),
        ]
    );
}

#[test]
fn skips_rules_about_columns_the_file_does_not_have() {
    let contract = Contract::parse(&format!("{SALES}\n{SENT_AFTER_SALE}")).unwrap();
    let checker = Checker::new(contract, Options::default(), |_| Err("no reference")).unwrap();
    let report = checker
        .check(Input::Csv(&b"sale,store,sold\na,1,02/01/2026\n"[..]))
        .unwrap();
    assert_eq!((report.errors(), report.findings.len()), (1, 0));
}

#[test]
fn applies_a_rule_only_when_its_condition_is_true() {
    let rule = "[[rule]]\nwhen = \"store = 5\"\ncheck = \"sent is not empty\"\nmessage = \"store 5 always sends\"";
    let report = check(
        rule,
        "a,5,01/01/2026,\nb,6,01/01/2026,\nc,,01/01/2026,\nd,5,01/01/2026,01/01/2026\n",
    );
    assert_eq!(
        summary(&report),
        [("sent+store".into(), Rule::Condition, vec![2])]
    );
    assert_eq!(report.findings[0].expectation, "store 5 always sends");
}

#[test]
fn reports_a_calculation_that_does_not_fit() {
    let nines = "9".repeat(38);
    let report = check(
        "[[rule]]\ncheck = \"store * 2 > 0\"",
        &format!("a,{nines},01/01/2026,\n"),
    );
    assert_eq!(
        notes(&report),
        ["the calculation needs more than 38 digits"]
    );
    assert!(!report.passed());
}

#[test]
fn warnings_do_not_fail_a_file_unless_it_is_strict() {
    let rules = "severity = \"warning\"\n[[unique]]\ncolumns = [\"sale\"]\nseverity = \"warning\"";
    let rows = "a,1,01/01/2026,\na,1,01/01/2026,soon\n";
    let report = check(rules, rows);
    assert!(report.passed());
    assert_eq!((report.errors(), report.warnings()), (0, 2));
    assert!(
        report
            .findings
            .iter()
            .all(|finding| finding.severity == Severity::Warning)
    );

    let strict = Options {
        strict: true,
        ..Options::default()
    };
    let report = check_with(rules, rows, strict);
    assert!(!report.passed());
    assert_eq!((report.errors(), report.warnings()), (2, 0));
}

#[test]
fn orders_findings_by_column_and_leaves_combinations_for_last() {
    let rules = format!(
        "[[unique]]\ncolumns = [\"sale\", \"sold\"]\n{SENT_AFTER_SALE}\n[[rule]]\ncheck = \"store < 5\"\n[[unique]]\ncolumns = [\"sale\"]"
    );
    let report = check(&rules, "a,1,02/01/2026,\na,9,02/01/2026,01/01/2026\nb,x\n");
    let order: Vec<_> = summary(&report)
        .into_iter()
        .map(|(subject, rule, _)| (subject, rule))
        .collect();
    assert_eq!(
        order,
        [
            ("rows".into(), Rule::FieldCount),
            ("sale".into(), Rule::Unique),
            ("store".into(), Rule::Condition),
            ("sale+sold".into(), Rule::Unique),
            ("sent+sold".into(), Rule::Condition),
        ]
    );
}

#[test]
fn compares_text_after_decoding_it() {
    let contract = "[file]\nencoding = \"windows-1252\"\n[[column]]\nname = \"city\"\ntype = \"text\"\nunique = true\n[[rule]]\ncheck = \"city = 'S\u{e3}o Jos\u{e9}'\"\n";
    let checker = Checker::new(
        Contract::parse(contract).unwrap(),
        Options::default(),
        |_| Err("no reference expected"),
    )
    .unwrap();
    let report = checker
        .check(Input::Csv(
            &b"city\nS\xE3o Jos\xE9\nS\xE3o Luis\nS\xE3o Jos\xE9\n"[..],
        ))
        .unwrap();
    assert_eq!(
        summary(&report),
        [
            ("city".into(), Rule::Unique, vec![4]),
            ("city".into(), Rule::Condition, vec![3]),
        ]
    );
    assert_eq!(report.findings[1].samples[0].values, ["S\u{e3}o Luis"]);
}
