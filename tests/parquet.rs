#![allow(clippy::unwrap_used, clippy::panic)]

mod support;
#[path = "support/table.rs"]
mod table;

use std::num::NonZeroUsize;
use std::path::Path;

use sheetguard::{
    Checker, ColumnProblem, Contract, Input, KeySet, Options, ReferenceError, Report, Rule, Stop,
    StoredType, Unit, infer, open,
};
use support::{Random, summary};
use table::{Values, write_parquet};

const PYARROW: [&str; 3] = [
    "tests/data/pyarrow_v1.parquet",
    "tests/data/pyarrow_v2.parquet",
    "tests/data/pyarrow_int96.parquet",
];

fn checker(contract: &str) -> Checker {
    let contract = Contract::parse(contract).unwrap_or_else(|error| panic!("{error}\n{contract}"));
    Checker::new(contract, Options::default(), |_| Err("no reference")).unwrap()
}

fn check(contract: &str, path: impl AsRef<Path>) -> Report {
    checker(contract)
        .check(open(path.as_ref()).unwrap())
        .unwrap()
}

fn column(name: &str, options: &str) -> String {
    format!(
        "[file]\nextra_columns = \"allow\"\n[[column]]\nname = \"{name}\"\nrequired = false\n{options}\n"
    )
}

fn shown_values(contract: &str, path: &str) -> Vec<(u64, String, Option<String>)> {
    let report = check(contract, path);
    assert_eq!(report.columns, [], "{path}");
    let samples = report
        .findings
        .into_iter()
        .flat_map(|finding| finding.samples);
    samples
        .map(|mut sample| {
            assert_eq!(sample.location.unit, Unit::Row);
            (sample.location.number, sample.values.remove(0), sample.note)
        })
        .collect()
}

#[test]
fn reads_every_supported_type_as_it_was_stored() {
    const NO_DATE: &str = "type = \"date\"\nformat = \"YYYY-MM-DD\"\nmax = 0001-01-01";
    const NO_MOMENT: &str =
        "type = \"datetime\"\nformat = \"YYYY-MM-DD hh:mm\"\nmax = 0001-01-01T00:00:00";
    const NO_NUMBER: &str = "type = \"decimal\"\nmax = -1000";
    const NO_INTEGER: &str = "type = \"integer\"\nmax = -1000";
    for path in PYARROW {
        for (name, options, expected) in [
            ("text", "type = \"text\"\nmax_length = 0", vec![(1, "a")]),
            (
                "category",
                "type = \"text\"\none_of = [\"x\"]",
                vec![(2, "y")],
            ),
            (
                "flag",
                "type = \"text\"\none_of = [\"true\"]",
                vec![(2, "false")],
            ),
            ("small", NO_INTEGER, vec![(1, "-1"), (2, "0"), (3, "1")]),
            (
                "large",
                NO_INTEGER,
                vec![(1, "18446744073709551615"), (2, "0"), (3, "1")],
            ),
            ("id", NO_INTEGER, vec![(1, "1"), (2, "2"), (3, "3")]),
            ("price", NO_NUMBER, vec![(1, "12.30"), (3, "-12.30")]),
            ("day", NO_DATE, vec![(1, "2026-02-28"), (2, "9999-12-31")]),
            ("millis", NO_MOMENT, vec![(1, "2026-03-05T14:30:07.123")]),
            ("micros", NO_MOMENT, vec![(1, "2026-03-05T14:30:07.123456")]),
            ("nothing", NO_DATE, vec![]),
        ] {
            let found = shown_values(&column(name, options), path);
            let found: Vec<(u64, &str)> = found
                .iter()
                .map(|(row, value, _)| (*row, value.as_str()))
                .collect();
            assert_eq!(found, expected, "{name} in {path}");
        }
    }
}

#[test]
fn explains_values_that_a_type_cannot_hold() {
    for path in PYARROW {
        for (name, options, row, value, note) in [
            (
                "bytes",
                "text",
                2,
                "\u{fffd}",
                "byte 0xFF is not valid UTF-8",
            ),
            ("huge", "decimal", 3, "", "more than 38 digits"),
            ("single", "decimal", 3, "NaN", "not a finite number"),
            ("double", "decimal", 3, "inf", "not a finite number"),
        ] {
            let found = shown_values(&column(name, &format!("type = \"{options}\"")), path);
            assert_eq!(found, [(row, value.to_owned(), Some(note.to_owned()))]);
        }
    }
}

#[test]
fn keeps_the_noise_of_floating_point_visible() {
    let contract = column("double", "type = \"decimal\"\nmax_decimals = 2");
    let report = check(&contract, PYARROW[0]);
    let finding = &report.findings[1];
    assert_eq!((finding.rule, finding.count), (Rule::Decimals, 1));
    assert_eq!(finding.samples[0].values, ["0.30000000000000004"]);
}

#[test]
fn does_not_count_zeros_added_by_the_scale_of_the_column() {
    let path = write_parquet(
        "scale.parquet",
        &[(
            "price",
            Values::Cents(vec![Some(1230), Some(1200), Some(1234)]),
        )],
        10,
    );
    let report = check(
        &column("price", "type = \"decimal\"\nmax_decimals = 1"),
        path,
    );
    assert_eq!(
        summary(&report),
        [("price".to_owned(), Rule::Decimals, vec![3])]
    );
}

#[test]
fn reports_a_column_of_another_type_once() {
    const DATE: &str = "type = \"date\"\nformat = \"YYYY-MM-DD\"";
    const DATETIME: &str = "type = \"datetime\"\nformat = \"YYYY-MM-DD hh:mm\"";
    for (name, options, stored) in [
        ("id", "type = \"text\"", StoredType::WholeNumber),
        ("price", "type = \"integer\"", StoredType::Decimal),
        ("double", "type = \"integer\"", StoredType::FloatingPoint),
        ("millis", DATE, StoredType::Datetime),
        ("day", DATETIME, StoredType::Date),
        ("text", "type = \"decimal\"", StoredType::Text),
        ("list", "type = \"text\"", StoredType::Nested),
        (
            "clock",
            DATETIME,
            StoredType::Other("time of day".to_owned()),
        ),
    ] {
        let contract = column(name, &format!("{options}\nunique = true"));
        let report = check(&contract, PYARROW[1]);
        assert_eq!((report.rows, report.errors()), (3, 1), "{name}");
        match report.columns.as_slice() {
            [
                ColumnProblem::OtherType {
                    name: found_name,
                    found,
                    ..
                },
            ] => assert_eq!((found_name.as_str(), found), (name, &stored)),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn compares_fractions_of_a_second() {
    let contract = column(
        "micros",
        "type = \"datetime\"\nformat = \"YYYY-MM-DD hh:mm:ss\"\nmax = 2026-03-05T14:30:07.123",
    );
    let report = check(&contract, PYARROW[0]);
    assert_eq!(
        summary(&report),
        [("micros".to_owned(), Rule::Range, vec![1])]
    );
    assert!(check(&contract.replace(".123", ".123456"), PYARROW[0]).passed());
}

#[test]
fn reads_files_written_by_duckdb() {
    let contract = r#"
[[column]]
name = "id"
type = "text"
pattern = 'SO-\d{4}'
unique = true

[[column]]
name = "big"
type = "decimal"

[[column]]
name = "price"
type = "decimal"
max = 498.75

[[column]]
name = "day"
type = "date"
format = "YYYY-MM-DD"

[[column]]
name = "moment"
type = "datetime"
format = "YYYY-MM-DD hh:mm:ss"

[[rule]]
check = "price = big * 1.25 and day - 2026-01-01 = big"

[[rule]]
check = "date(moment) <= day"
"#;
    let report = check(contract, "tests/data/duckdb.parquet");
    assert_eq!(report.rows, 400);
    assert!(report.passed(), "{report:#?}");
}

const DELIVERY: &str = r#"
[file]
null_values = ["none"]

[[column]]
name = "code"
type = "text"
pattern = '[A-C]\d{2}'

[[column]]
name = "units"
type = "integer"
min = 0
required = false

[[column]]
name = "price"
type = "decimal"
max = 40

[[column]]
name = "sold"
type = "date"
format = "YYYY-MM-DD"
max = 1970-02-20

[[column]]
name = "paid"
type = "date"
format = "YYYY-MM-DD"
required = false

[[unique]]
columns = ["code", "units"]

[[rule]]
check = "paid >= sold"

[[rule]]
when = "code = 'A07' or code = 'B11'"
check = "price * units <= 100"
"#;

#[test]
fn gives_the_same_verdict_for_the_same_data_in_both_formats() {
    let mut random = Random::new(0xBA5E);
    for round in 0..40 {
        let rows = random.below(3_000);
        let mut csv = "code,units,price,sold,paid\n".to_owned();
        let (mut codes, mut units, mut prices) = (vec![], vec![], vec![]);
        let (mut sold, mut paid) = (vec![], vec![]);
        for _ in 0..rows {
            let mut some = |chance: usize| random.below(chance) > 0;
            let present = [some(50), some(5), some(50), some(50), some(5)];
            let code = match random.below(30) {
                0 => "none".to_owned(),
                1 => "a1".to_owned(),
                kind => format!("{}{:02}", ["A", "B", "C"][kind % 3], random.below(100)),
            };
            let code = present[0].then_some(code);
            let unit = present[1].then(|| random.below(400) as i64 - 4);
            let cents = present[2].then(|| random.below(4_100) as i64 - 20);
            let days = [present[3], present[4]].map(|some| some.then(|| random.below(52) as i32));
            let date = |days: Option<i32>| {
                days.map_or(String::new(), |days| {
                    format!("1970-{:02}-{:02}", 1 + days / 31, 1 + days % 31)
                })
            };
            let price = cents.map_or(String::new(), |cents| {
                let sign = if cents < 0 { "-" } else { "" };
                format!("{sign}{}.{:02}", cents.abs() / 100, cents.abs() % 100)
            });
            csv.push_str(&format!(
                "{},{},{price},{},{}\n",
                code.as_deref().unwrap_or_default(),
                unit.map_or(String::new(), |unit| unit.to_string()),
                date(days[0]),
                date(days[1]),
            ));
            codes.push(code);
            units.push(unit);
            prices.push(cents);
            sold.push(days[0]);
            paid.push(days[1]);
        }
        let path = write_parquet(
            "same_data.parquet",
            &[
                ("code", Values::Text(codes)),
                ("units", Values::Whole(units)),
                ("price", Values::Cents(prices)),
                ("sold", Values::Days(sold)),
                ("paid", Values::Days(paid)),
            ],
            1 + random.below(2_500),
        );
        let checker = checker(DELIVERY);
        let from_csv = checker.check(Input::Csv(csv.as_bytes())).unwrap();
        let from_parquet = checker.check(open(&path).unwrap()).unwrap();
        assert_eq!(from_csv.rows, from_parquet.rows);
        assert_eq!(from_csv.missing_rows, from_parquet.missing_rows);
        assert!(rows < 500 || from_csv.findings.len() > 8, "{from_csv:#?}");
        let counts = |report: &Report| -> Vec<u64> {
            report
                .findings
                .iter()
                .map(|finding| finding.count)
                .collect()
        };
        assert_eq!(counts(&from_csv), counts(&from_parquet), "round {round}");
        let lines_as_rows: Vec<_> = summary(&from_csv)
            .into_iter()
            .map(|(subject, rule, lines)| {
                (subject, rule, lines.iter().map(|line| line - 1).collect())
            })
            .collect();
        assert_eq!(lines_as_rows, summary(&from_parquet), "round {round}");
    }
}

#[test]
fn points_at_the_first_row_of_a_repeated_key_across_row_groups() {
    let mut ids: Vec<Option<i64>> = (0..2_500).map(Some).collect();
    ids[2_400] = Some(1_100);
    let path = write_parquet("keys.parquet", &[("id", Values::Whole(ids))], 1_500);
    let report = check(&column("id", "type = \"integer\"\nunique = true"), path);
    let sample = &report.findings[0].samples[0];
    assert_eq!(sample.location.number, 2_401);
    assert_eq!(sample.note.as_deref(), Some("first seen in row 1101"));
}

#[test]
fn looks_up_references_in_parquet() {
    let sales = Contract::parse(
        "[[column]]\nname = \"store\"\ntype = \"integer\"\n[[reference]]\nname = \"stores\"\ncolumns = [\"store\"]\nkey = [\"id\"]\ncontract = \"stores.toml\"\n",
    )
    .unwrap();
    let load = |ids: Vec<Option<i64>>| {
        let path = write_parquet("stores.parquet", &[("id", Values::Whole(ids))], 10);
        let stores = Contract::parse("[[column]]\nname = \"id\"\ntype = \"integer\"\n").unwrap();
        Checker::new(sales.clone(), Options::default(), |reference| {
            KeySet::read(open(&path).unwrap(), &stores, reference, Options::default())
        })
    };
    let checker = load(vec![Some(7), Some(12)]).unwrap();
    let report = checker
        .check(Input::Csv(&b"store\n7\n8\n12\n"[..]))
        .unwrap();
    assert_eq!(
        summary(&report),
        [("store".to_owned(), Rule::Reference, vec![3])]
    );
    assert!(matches!(
        load(vec![Some(7), None]),
        Err(ReferenceError::Broken)
    ));
}

#[test]
fn counts_rows_even_when_no_column_can_be_checked() {
    let path = write_parquet(
        "rows.parquet",
        &[("id", Values::Whole(vec![Some(1); 1_500]))],
        1_000,
    );
    let report = check("[[column]]\nname = \"id\"\ntype = \"text\"\n", &path);
    assert_eq!((report.rows, report.columns.len()), (1_500, 1));

    let report = check("[[column]]\nname = \"other\"\ntype = \"text\"\n", &path);
    assert_eq!(report.stop, Some(Stop::NoKnownColumn));
}

#[test]
fn a_damaged_file_fails_instead_of_crashing_or_passing_in_silence() {
    let good = std::fs::read(PYARROW[1]).unwrap();
    let contract =
        column("price", "type = \"decimal\"") + "[[column]]\nname = \"text\"\ntype = \"text\"\n";
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("damaged.parquet");
    let mut random = Random::new(0xDEAD);
    let mut stopped = 0;
    for round in 0..600 {
        let mut bytes = good.clone();
        if round % 6 == 0 {
            bytes.truncate(4 + random.below(good.len() - 4));
        } else {
            for _ in 0..=random.below(4) {
                bytes[4 + random.below(good.len() - 4)] = random.below(256) as u8;
            }
        }
        std::fs::write(&path, &bytes).unwrap();
        let report = check(&contract, &path);
        match report.stop {
            Some(Stop::BrokenParquet(_)) => stopped += 1,
            Some(Stop::NoKnownColumn) | None => assert_ne!(round % 6, 0),
            other => panic!("{other:?}"),
        }
        let _ = infer(open(&path).unwrap()).map(|draft| draft.to_string());
    }
    assert!(stopped > 300, "{stopped}");
}

#[test]
fn a_table_always_meets_the_contract_written_from_it() {
    for path in PYARROW
        .into_iter()
        .chain(["tests/data/duckdb.parquet", "examples/stock.parquet"])
    {
        let contract = infer(open(Path::new(path)).unwrap()).unwrap().to_string();
        let report = check(&contract, path);
        assert!(report.passed(), "{contract}\n{report:#?}");
    }
}

#[test]
fn learns_from_stored_types_instead_of_guessing() {
    let codes = (0..30).map(|row| Some(format!("{row:04}"))).collect();
    let costs = (0..30).map(|row| Some(f64::from(row) / 4.0)).collect();
    let path = write_parquet(
        "learn.parquet",
        &[
            ("code", Values::Text(codes)),
            ("id", Values::Whole((0..30).map(Some).collect())),
            ("price", Values::Cents((0..30).map(Some).collect())),
            ("cost", Values::Floating(costs)),
        ],
        10,
    );
    let contract = infer(open(&path).unwrap()).unwrap().to_string();
    let columns = contract.split_once("\n[[column]]").unwrap().1;
    assert_eq!(
        columns,
        r#"
name = "code"
type = "text"
pattern = '\d{4}'
unique = true

[[column]]
name = "id"
type = "integer"
# min = 0
# max = 29

[[column]]
name = "price"
type = "decimal"
max_decimals = 2
# min = 0
# max = 0.29

[[column]]
name = "cost"
type = "decimal"
# max_decimals = 2
# min = 0
# max = 7.25
"#
    );
}

#[test]
fn divides_large_row_groups_without_losing_or_repeating_rows() {
    const ROWS: usize = 150_000;
    let contract = r#"
[[column]]
name = "id"
type = "integer"
unique = true

[[column]]
name = "code"
type = "text"
required = false
pattern = '[a-z]\d+'
"#;
    let row_with = |row: usize| (row != 140_000).then_some(row as i64);
    let id = |row| match row_with(row) {
        Some(140_001) => Some(65_537),
        id => id,
    };
    let code = |row: usize| match row {
        65_536 | 65_537 | 131_073 | 149_999 => Some("?".to_owned()),
        row if row % 7 == 0 => None,
        row => Some(format!("c{}", row % 900)),
    };
    for (name, rows_per_group) in [("one_group.parquet", ROWS), ("groups.parquet", 70_000)] {
        let path = write_parquet(
            name,
            &[
                ("id", Values::Whole((1..=ROWS).map(id).collect())),
                ("code", Values::Text((1..=ROWS).map(code).collect())),
            ],
            rows_per_group,
        );
        for (threads, key_memory) in [(1, usize::MAX), (4, 0)] {
            let options = Options {
                threads: NonZeroUsize::new(threads).unwrap(),
                key_memory,
                ..Options::default()
            };
            let checker =
                Checker::new(Contract::parse(contract).unwrap(), options, |_| Err("none"));
            let report = checker.unwrap().check(open(&path).unwrap()).unwrap();
            assert_eq!(report.rows, ROWS as u64);
            assert_eq!(
                summary(&report),
                [
                    ("id".into(), Rule::Required, vec![140_000]),
                    ("id".into(), Rule::Unique, vec![140_001]),
                    (
                        "code".into(),
                        Rule::Pattern,
                        vec![65_536, 65_537, 131_073, 149_999]
                    ),
                ]
            );
        }
    }
}
