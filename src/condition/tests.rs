use proptest::prelude::*;
use proptest::sample::select;

use super::*;
use crate::contract::Contract;
use crate::number::NumberFormat;
use crate::row::Value;

const COLUMNS: [(&str, &str); 7] = [
    ("price", "type = \"decimal\""),
    ("units", "type = \"integer\""),
    ("status", "type = \"text\""),
    ("unit cost", "type = \"decimal\""),
    ("sold", "type = \"date\"\nformat = \"YYYY-MM-DD\""),
    ("due", "type = \"date\"\nformat = \"YYYY-MM-DD\""),
    (
        "packed",
        "type = \"datetime\"\nformat = \"YYYY-MM-DDThh:mm:ss\"",
    ),
];

fn columns() -> Vec<Column> {
    let source: String = COLUMNS
        .iter()
        .map(|(name, options)| format!("[[column]]\nname = \"{name}\"\n{options}\n"))
        .collect();
    Contract::parse(&source).unwrap().columns
}

fn row(cells: [&str; 7]) -> Row {
    let columns = columns();
    let mut row = Row::new(columns.len());
    for (index, (column, text)) in columns.iter().zip(cells).enumerate() {
        if text.is_empty() {
            row.set_empty(index);
        } else {
            row.set(index, column.read(text, &NumberFormat::PLAIN).unwrap());
        }
    }
    row
}

fn full_row() -> Row {
    row([
        "2.50",
        "4",
        "sent",
        "-1.5",
        "2026-02-27",
        "2026-03-02",
        "2026-02-27T18:30:00",
    ])
}

fn holds(source: &str, row: &Row) -> Option<bool> {
    Condition::compile(source, &columns())
        .unwrap_or_else(|error| panic!("{source}: {error}"))
        .holds(row)
        .unwrap()
}

fn problem(source: &str) -> String {
    match Condition::compile(source, &columns()) {
        Ok(_) => panic!("{source} was accepted"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn evaluates_arithmetic_and_comparisons() {
    let row = full_row();
    for (source, expected) in [
        ("price * units = 10", true),
        ("price * units = 10.01", false),
        ("price + units * 2 = 10.5", true),
        ("(price + units) * 2 = 13", true),
        ("units - 1 - 1 = 2", true),
        ("units - (1 - 1) = 4", true),
        ("-units + 5 = 1", true),
        ("units * -2 = -8", true),
        ("- -units = 4", true),
        ("abs(`unit cost`) = 1.5", true),
        ("abs(price - 2.51) <= 0.01", true),
        ("abs(price - 2.511) <= 0.01", false),
        ("units != 4", false),
        ("units < 4", false),
        ("units <= 4", true),
        ("units > 4", false),
        ("units >= 4", true),
        ("status = \"sent\"", true),
        ("status = 'Sent'", false),
        ("status != 'open'", true),
    ] {
        assert_eq!(holds(source, &row), Some(expected), "{source}");
    }
}

#[test]
fn evaluates_dates() {
    let row = full_row();
    for (source, expected) in [
        ("due > sold", true),
        ("due - sold = 3", true),
        ("sold - due = -3", true),
        ("sold = 2026-02-27", true),
        ("sold < 2026-02-27", false),
        ("date(packed) = sold", true),
        ("packed > 2026-02-27T18:29:59", true),
        ("date(packed) - sold = 0", true),
        ("due - 2026-01-01 = 60", true),
    ] {
        assert_eq!(holds(source, &row), Some(expected), "{source}");
    }
}

#[test]
fn binds_not_tighter_than_and_and_tighter_than_or() {
    let row = full_row();
    for (source, expected) in [
        ("units = 4 or units = 5 and units = 6", true),
        ("(units = 4 or units = 5) and units = 6", false),
        ("not units = 5 and units = 4", true),
        ("not (units = 5 or units = 4)", false),
        ("not units = 4 or units = 4", true),
        ("not not units = 4", true),
    ] {
        assert_eq!(holds(source, &row), Some(expected), "{source}");
    }
}

#[test]
fn follows_three_valued_logic_when_a_cell_is_empty() {
    let row = row(["", "4", "", "1", "2026-02-27", "", ""]);
    let truths = [
        ("units = 4", Some(true)),
        ("units = 5", Some(false)),
        ("price = 1", None),
    ];
    for (left, a) in truths {
        assert_eq!(holds(&format!("not {left}"), &row), a.map(|a| !a));
        for (right, b) in truths {
            let both = match (a, b) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (Some(true), Some(true)) => Some(true),
                _ => None,
            };
            let either = match (a, b) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            };
            assert_eq!(holds(&format!("{left} and {right}"), &row), both);
            assert_eq!(holds(&format!("{left} or {right}"), &row), either);
        }
    }
    for source in [
        "price * units > 0",
        "abs(-price) > 0",
        "due >= sold",
        "due - sold > 0",
        "date(packed) = sold",
        "status != 'x'",
    ] {
        assert_eq!(holds(source, &row), None, "{source}");
    }
    assert_eq!(holds("price is empty", &row), Some(true));
    assert_eq!(holds("price is not empty", &row), Some(false));
    assert_eq!(holds("units is empty or price > 1", &row), None);
}

#[test]
fn reports_results_that_do_not_fit_instead_of_guessing() {
    let row = row([&"9".repeat(38), "4", "x", "1", "", "", ""]);
    let condition = |source| Condition::compile(source, &columns()).unwrap();
    assert!(condition("price * units > 0").holds(&row).is_err());
    assert!(condition("price + 1 > 0").holds(&row).is_err());
    assert_eq!(
        condition("units = 5 and price * units > 0").holds(&row),
        Ok(Some(false))
    );
}

#[test]
fn lists_each_column_once_in_order_of_appearance() {
    let condition = Condition::compile("due >= sold and due - sold < units", &columns());
    assert_eq!(condition.unwrap().columns(), [5, 4, 1]);
}

#[test]
fn explains_what_is_wrong_and_where() {
    for (source, expected) in [
        (
            "",
            "expected a column or a value, found the end (character 1)",
        ),
        (
            "units >",
            "expected a column or a value, found the end (character 8)",
        ),
        (
            "units = 1 2",
            "expected an operator, found `2` (character 11)",
        ),
        (
            "units AND price",
            "expected an operator, found `AND` (character 7)",
        ),
        ("(units = 1", "expected `)`, found the end (character 11)"),
        (
            "units == 1",
            "expected a column or a value, found `=` (character 8)",
        ),
        (
            "price is null",
            "expected `empty`, found `null` (character 10)",
        ),
        ("price / 2 = 1", "unexpected '/' (character 7)"),
        (
            "status = 'x",
            "the ' opened here is never closed (character 10)",
        ),
        (
            "1 < units < 5",
            "comparisons cannot be chained, join them with `and` (character 11)",
        ),
        (
            "prise > 1",
            "there is no column `prise`, did you mean `price`? (character 1)",
        ),
        ("weight > 1", "there is no column `weight` (character 1)"),
        (
            "round(price) = 1",
            "there is no function `round`, only `abs` and `date` (character 1)",
        ),
        (
            "price = 1,5",
            "not a number, `,` is not the decimal separator, `.` is (character 9)",
        ),
        (
            "sold > 2026-02-30",
            "not a date, day 30 does not exist in month 2 of 2026 (character 8)",
        ),
        (
            "status = 1",
            "`=` cannot compare text with a number (character 8)",
        ),
        (
            "packed >= sold",
            "`>=` cannot compare a date and time with a date (character 8)",
        ),
        (
            "status > 'a'",
            "text can only be compared with `=` and `!=` (character 8)",
        ),
        (
            "sold + 1 > due",
            "`+` needs numbers, this is a date (character 1)",
        ),
        (
            "due - 1 > sold",
            "a date minus needs a date, this is a number (character 7)",
        ),
        (
            "packed - packed > 1",
            "`-` needs numbers or dates, this is a date and time (character 1)",
        ),
        (
            "date(sold) = due",
            "`date` needs a date and time, this is a date (character 6)",
        ),
        (
            "price",
            "a condition needs a comparison, this is a number (character 1)",
        ),
        (
            "price = (units = 1)",
            "a comparison needs values, this is a condition (character 16)",
        ),
        (
            "price + 1 is empty",
            "`is empty` applies to a column (character 7)",
        ),
        (
            "1 = 1",
            "the condition does not mention any column (character 1)",
        ),
        (
            "\u{e7} = 'x",
            "the ' opened here is never closed (character 5)",
        ),
    ] {
        assert_eq!(problem(source), expected, "{source}");
    }
}

#[test]
fn limits_the_size_of_a_condition() {
    let nested = format!("{}units{} = 1", "(".repeat(100), ")".repeat(100));
    assert_eq!(holds(&nested, &full_row()), Some(false));
    for source in [
        "(".repeat(100_000),
        format!("units{} = 1", " + 1".repeat(500)),
    ] {
        assert!(problem(&source).starts_with("more than 256 words and symbols"));
    }
}

#[test]
fn keeps_typed_values_apart_in_a_row() {
    let row = full_row();
    assert_eq!(row.value(2), Some(Value::Text("sent")));
    assert_eq!(row.number(2), None);
    assert_eq!(row.text(0), None);
}

#[derive(Debug, Clone)]
enum Sum {
    Cell(usize),
    Number(u8),
    Minus(Box<Self>),
    Size(Box<Self>),
    Joined(Box<Self>, char, Box<Self>),
}

#[derive(Debug, Clone)]
enum Truth {
    Compared(Sum, &'static str, Sum),
    IsEmpty(usize),
    IsNotEmpty(usize),
    Not(Box<Self>),
    Joined(Box<Self>, &'static str, Box<Self>),
}

const NUMBERS: [(usize, &str); 3] = [(0, "price"), (1, "units"), (3, "`unit cost`")];

impl Sum {
    fn write(&self, tightness: u8) -> String {
        let (own, text) = match self {
            Self::Cell(index) => (3, NUMBERS[*index].1.to_owned()),
            Self::Number(number) => (3, number.to_string()),
            Self::Minus(inner) => (3, format!("-{}", inner.write(3))),
            Self::Size(inner) => (3, format!("abs({})", inner.write(1))),
            Self::Joined(left, operator, right) => {
                let own = if *operator == '*' { 2 } else { 1 };
                let (left, right) = (left.write(own), right.write(own + 1));
                (own, format!("{left} {operator} {right}"))
            }
        };
        parenthesized(text, own < tightness)
    }

    fn value(&self, cells: [Option<i8>; 3]) -> Option<i128> {
        Some(match self {
            Self::Cell(index) => cells[*index]?.into(),
            Self::Number(number) => (*number).into(),
            Self::Minus(inner) => -inner.value(cells)?,
            Self::Size(inner) => inner.value(cells)?.abs(),
            Self::Joined(left, operator, right) => {
                let (left, right) = (left.value(cells)?, right.value(cells)?);
                match operator {
                    '+' => left + right,
                    '-' => left - right,
                    _ => left * right,
                }
            }
        })
    }
}

impl Truth {
    fn write(&self, tightness: u8) -> String {
        let (own, text) = match self {
            Self::Compared(left, operator, right) => (
                4,
                format!("{} {operator} {}", left.write(1), right.write(1)),
            ),
            Self::IsEmpty(index) => (4, format!("{} is empty", NUMBERS[*index].1)),
            Self::IsNotEmpty(index) => (4, format!("{} is not empty", NUMBERS[*index].1)),
            Self::Not(inner) => (3, format!("not {}", inner.write(3))),
            Self::Joined(left, operator, right) => {
                let own = if *operator == "and" { 2 } else { 1 };
                let (left, right) = (left.write(own), right.write(own + 1));
                (own, format!("{left} {operator} {right}"))
            }
        };
        parenthesized(text, own < tightness)
    }

    fn value(&self, cells: [Option<i8>; 3]) -> Option<bool> {
        match self {
            Self::Compared(left, operator, right) => {
                let (left, right) = (left.value(cells)?, right.value(cells)?);
                Some(match *operator {
                    "=" => left == right,
                    "!=" => left != right,
                    "<" => left < right,
                    "<=" => left <= right,
                    ">" => left > right,
                    _ => left >= right,
                })
            }
            Self::IsEmpty(index) => Some(cells[*index].is_none()),
            Self::IsNotEmpty(index) => Some(cells[*index].is_some()),
            Self::Not(inner) => inner.value(cells).map(|truth| !truth),
            Self::Joined(left, operator, right) => {
                let sides = [left.value(cells), right.value(cells)];
                let decisive = *operator == "or";
                if sides.contains(&Some(decisive)) {
                    Some(decisive)
                } else if sides.contains(&None) {
                    None
                } else {
                    Some(!decisive)
                }
            }
        }
    }
}

fn parenthesized(text: String, is_needed: bool) -> String {
    if is_needed { format!("({text})") } else { text }
}

fn sum() -> impl Strategy<Value = Sum> {
    let leaf = prop_oneof![
        (0..NUMBERS.len()).prop_map(Sum::Cell),
        any::<u8>().prop_map(Sum::Number),
    ];
    leaf.prop_recursive(3, 8, 2, |inner| {
        let inner = inner.prop_map(Box::new);
        let operator = select(vec!['+', '-', '*']);
        prop_oneof![
            inner.clone().prop_map(Sum::Minus),
            inner.clone().prop_map(Sum::Size),
            (inner.clone(), operator, inner)
                .prop_map(|(left, operator, right)| Sum::Joined(left, operator, right)),
        ]
    })
}

fn truth() -> impl Strategy<Value = Truth> {
    let comparison = select(vec!["=", "!=", "<", "<=", ">", ">="]);
    let leaf = prop_oneof![
        3 => (sum(), comparison, sum())
            .prop_map(|(left, operator, right)| Truth::Compared(left, operator, right)),
        1 => (0..NUMBERS.len()).prop_map(Truth::IsEmpty),
        1 => (0..NUMBERS.len()).prop_map(Truth::IsNotEmpty),
    ];
    leaf.prop_recursive(3, 8, 2, |inner| {
        let inner = inner.prop_map(Box::new);
        prop_oneof![
            inner.clone().prop_map(Truth::Not),
            (inner.clone(), select(vec!["and", "or"]), inner)
                .prop_map(|(left, operator, right)| Truth::Joined(left, operator, right)),
        ]
    })
}

proptest! {
    #[test]
    fn agrees_with_a_direct_evaluation(truth in truth(), cells in any::<[Option<i8>; 3]>()) {
        let source = format!("price is empty and price is not empty or {}", truth.write(2));
        let compiled = Condition::compile(&source, &columns());
        prop_assume!(!matches!(&compiled, Err(error) if error.to_string().contains("256")));
        let mut row = Row::new(COLUMNS.len());
        for ((column, _), cell) in NUMBERS.into_iter().zip(cells) {
            match cell {
                Some(number) => row.set(column, Value::Number(i64::from(number).into())),
                None => row.set_empty(column),
            }
        }
        prop_assert_eq!(compiled.unwrap().holds(&row), Ok(truth.value(cells)), "{}", source);
    }
}
