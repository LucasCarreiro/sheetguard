use super::*;

fn column(options: &str) -> Result<Column, String> {
    let source = format!("[[column]]\nname = \"c\"\n{options}\n");
    Contract::parse(&source)
        .map(|mut contract| contract.columns.remove(0))
        .map_err(|error| error.to_string())
}

fn problem(source: &str) -> String {
    Contract::parse(source).unwrap_err().to_string()
}

#[test]
fn is_strict_unless_told_otherwise() {
    let contract = Contract::parse("[[column]]\nname = \"id\"\ntype = \"integer\"\n").unwrap();
    assert!(contract.columns[0].required);
    assert_eq!(contract.file.delimiter, b',');
    assert_eq!(contract.file.encoding, Encoding::Utf8);
    assert_eq!(contract.file.numbers, NumberFormat::PLAIN);
    assert_eq!(contract.file.column_order, ColumnOrder::Fixed);
    assert_eq!(contract.file.extra_columns, ExtraColumns::Reject);
    assert_eq!(contract.file.min_rows, 1);
}

#[test]
fn points_at_the_line_of_a_mistake() {
    let source = "[file]\ndelimiter = \";\"\n\n[[column]]\nname = \"sku\"\ntype = \"text\"\nmax_decimals = 2\n";
    assert_eq!(
        problem(source),
        "line 7: column `sku`: `max_decimals` does not apply to type text"
    );
    let source =
        "[[column]]\nname = \"a\"\ntype = \"text\"\n\n[[column]]\nname = \"a\"\ntype = \"text\"\n";
    assert_eq!(problem(source), "line 6: column `a` is declared twice");
}

#[test]
fn names_misspelled_options() {
    let error = column("type = \"text\"\nreqired = false").unwrap_err();
    assert!(error.contains("line 4"), "{error}");
    assert!(error.contains("unknown field `reqired`"), "{error}");
}

#[test]
fn refuses_a_contract_without_columns() {
    assert_eq!(
        problem("[file]\ndelimiter = \";\"\n"),
        "line 1: the contract has no [[column]] table"
    );
}

#[test]
fn refuses_separators_that_make_numbers_ambiguous() {
    let columns = "[[column]]\nname = \"c\"\ntype = \"text\"\n";
    for (file, expected) in [
        (
            "thousands_separator = \".\"",
            "line 2: decimal and thousands separators are both `.`",
        ),
        (
            "decimal_separator = \"ab\"",
            "line 2: `decimal_separator` must be one character that is not a letter, a digit or a sign",
        ),
        (
            "delimiter = \"\"",
            "line 2: `delimiter` must be one ASCII character that is not a letter, a digit or a quote",
        ),
    ] {
        assert_eq!(problem(&format!("[file]\n{file}\n{columns}")), expected);
    }
}

#[test]
fn keeps_decimal_bounds_exact() {
    let Kind::Decimal { bounds, .. } =
        column("type = \"decimal\"\nmin = 0.1\nmax = \"12345678901234567890.01\"")
            .unwrap()
            .kind
    else {
        panic!("not a decimal column");
    };
    let read = |text| NumberFormat::PLAIN.parse(text).unwrap();
    assert!(bounds.contains(&read("0.1")));
    assert!(!bounds.contains(&read("0.09999999999999999999")));
    assert!(bounds.contains(&read("12345678901234567890.01")));
    assert!(!bounds.contains(&read("12345678901234567890.02")));
    assert_eq!(bounds.to_string(), "0.1 to 12345678901234567890.01");
}

#[test]
fn refuses_bounds_of_the_wrong_kind() {
    for (options, expected) in [
        (
            "type = \"decimal\"\nmin = 1234567890.1234567",
            "line 4: column `c`: `min` must be a number, quoted when it has more than 15 digits",
        ),
        (
            "type = \"integer\"\nmax = 1.5",
            "line 4: column `c`: `max` must be a whole number",
        ),
        (
            "type = \"date\"\nformat = \"YYYY-MM-DD\"\nmin = \"2026-01-01\"",
            "line 5: column `c`: `min` must be a date such as 2026-01-31, without quotes",
        ),
        (
            "type = \"datetime\"\nformat = \"YYYY-MM-DD hh:mm\"\nmax = 2026-12-31",
            "line 5: column `c`: `max` must be a local date and time such as 2026-01-31T23:59:59, without quotes",
        ),
        (
            "type = \"integer\"\nmin = 10\nmax = 9",
            "line 4: column `c`: `min` is greater than `max`",
        ),
        (
            "type = \"text\"\nmin_length = 3\nmax_length = 2",
            "line 4: column `c`: `min_length` is greater than `max_length`",
        ),
    ] {
        assert_eq!(column(options).unwrap_err(), expected);
    }
}

#[test]
fn explains_date_formats() {
    assert_eq!(
        column("type = \"date\"").unwrap_err(),
        "line 2: column `c`: `format` is required for type date, such as \"DD/MM/YYYY\""
    );
    assert_eq!(
        column("type = \"date\"\nformat = \"DD/MM/YY\"").unwrap_err(),
        "line 4: column `c`: `YY` is not a date part; use YYYY, MM, DD, hh, mm and ss"
    );
}

#[test]
fn matches_patterns_against_the_whole_cell() {
    let Kind::Text(rules) = column("type = \"text\"\npattern = \"A|BC\"").unwrap().kind else {
        panic!("not a text column");
    };
    let regex = rules.pattern.unwrap().regex;
    assert!(regex.is_match("BC"));
    assert!(!regex.is_match("ABC"));
    assert!(!regex.is_match("A\n"));
    assert!(
        column("type = \"text\"\npattern = \"(\"")
            .unwrap_err()
            .starts_with("line 4: column `c`: regex parse error")
    );
    assert!(column("type = \"text\"\npattern = \"a)(b\"").is_err());
    assert_eq!(
        column("type = \"text\"\none_of = []").unwrap_err(),
        "line 4: column `c`: `one_of` is empty"
    );
}

const ORDERS: &str = r#"
[[column]]
name = "order"
type = "text"

[[column]]
name = "item"
type = "integer"
"#;

fn orders_problem(table: &str) -> String {
    problem(&format!("{ORDERS}\n{table}\n"))
}

#[test]
fn reads_the_rules_that_span_columns() {
    let contract = Contract::parse(&format!(
        r#"
{ORDERS}
unique = true
severity = "warning"

[[unique]]
columns = ["item", "order"]

[[reference]]
name = "orders"
columns = ["order"]
contract = "orders.toml"

[[rule]]
check = "item > 0"
when = "order != 'X' and item != 5"
"#
    ))
    .unwrap();
    let uniques: Vec<_> = contract
        .uniques
        .iter()
        .map(|unique| (unique.columns.as_slice(), unique.severity))
        .collect();
    assert_eq!(
        uniques,
        [
            ([1].as_slice(), Severity::Warning),
            ([1, 0].as_slice(), Severity::Error)
        ]
    );
    let reference = &contract.references()[0];
    assert_eq!(reference.key[0].name, "order");
    assert_eq!(reference.file(), None);
    assert_eq!(contract.rules[0].columns, [1, 0]);
}

#[test]
fn points_at_mistakes_in_rules_that_span_columns() {
    for (table, expected) in [
        (
            "[[unique]]\ncolumns = [\"order\", \"itm\"]",
            "line 11: there is no column `itm`",
        ),
        (
            "[[unique]]\ncolumns = [\n  \"order\",\n  \"order\",\n]",
            "line 13: column `order` is listed twice",
        ),
        ("[[unique]]\ncolumns = []", "line 11: `columns` is empty"),
        (
            "[[reference]]\nname = \"x\"\ncolumns = [\"order\"]\nkey = [\"a\", \"b\"]\ncontract = \"x.toml\"",
            "line 13: `columns` and `key` must list the same number of columns",
        ),
        (
            "[[reference]]\nname = \" \"\ncolumns = [\"order\"]\ncontract = \"x.toml\"",
            "line 11: `name` is empty",
        ),
        (
            "[[rule]]\ncheck = \"item > 0\"\nmessage = \"\"",
            "line 12: `message` is empty",
        ),
        (
            "[[rule]]\ncheck = \"item > 0\"\nwhen = \"ordr = 'X'\"",
            "line 12: `when`: there is no column `ordr`, did you mean `order`? (character 1)",
        ),
    ] {
        assert_eq!(orders_problem(table), expected, "{table}");
    }
    let error = orders_problem("[[rule]]\ncheck = \"item > 0\"\nseverity = \"info\"");
    assert!(error.contains("unknown variant `info`"), "{error}");
}

#[test]
fn reads_how_much_change_is_normal() {
    let columns = "[[column]]\nname = \"c\"\ntype = \"text\"\ncompare = false\n";
    let contract = Contract::parse(&format!("[compare]\nrows = 250\nempty = 2.5\n{columns}"));
    let contract = contract.unwrap();
    assert!(!contract.columns[0].is_compared);
    let expected = CompareRules {
        rows: 2.5,
        empty: 0.025,
        shift: 0.1,
        value: 0.01,
        same_rows: SameRows::Reject,
    };
    assert_eq!(contract.compare, expected);

    for (option, expected) in [
        (
            "rows = -1",
            "line 2: `rows` must be a percentage, 0 or more",
        ),
        (
            "shift = 101",
            "line 2: `shift` must be a percentage from 0 to 100",
        ),
        (
            "empty = nan",
            "line 2: `empty` must be a percentage from 0 to 100",
        ),
    ] {
        assert_eq!(
            problem(&format!("[compare]\n{option}\n{columns}")),
            expected
        );
    }
}
