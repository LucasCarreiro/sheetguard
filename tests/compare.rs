#![allow(clippy::unwrap_used, clippy::panic)]

mod support;
#[path = "support/table.rs"]
mod table;

use std::fmt::Write;
use std::num::NonZeroUsize;
use std::path::Path;

use sheetguard::{
    Change, ColumnProblem, CompareError, Comparer, Contract, Drift, Input, Limit, Pair, Share,
    Side, Stop, ValueShares, open,
};
use support::Random;
use table::{Values, write_parquet};

const CONTRACT: &str = r#"
[[column]]
name = "sale"
type = "integer"
unique = true

[[column]]
name = "day"
type = "date"
format = "YYYY-MM-DD"

[[column]]
name = "store"
type = "integer"

[[column]]
name = "price"
type = "decimal"

[[column]]
name = "note"
type = "text"
required = false
"#;

const HEADER: &str = "sale,day,store,price,note\n";

struct Sale {
    number: usize,
    day: usize,
    store: usize,
    price: String,
    note: &'static str,
}

impl Sale {
    fn at(row: usize) -> Self {
        Self {
            number: row,
            day: 1 + row % 28,
            store: 1 + row % 5,
            price: format!("{}.50", 1 + row / 5 * 7 % 90),
            note: ["", "", "", "gift"][row / 5 % 4],
        }
    }
}

fn sales(rows: usize) -> Vec<Sale> {
    (0..rows).map(Sale::at).collect()
}

fn changed(rows: usize, change: impl Fn(&mut Sale)) -> Vec<Sale> {
    let mut sales = sales(rows);
    sales.iter_mut().for_each(change);
    sales
}

fn csv(sales: &[Sale]) -> String {
    let mut file = HEADER.to_owned();
    for sale in sales {
        writeln!(
            file,
            "{},2026-07-{:02},{},{},{}",
            sale.number, sale.day, sale.store, sale.price, sale.note
        )
        .unwrap();
    }
    file
}

fn compare_with(contract: &str, previous: &str, current: &str) -> Drift {
    let contract = Contract::parse(contract).unwrap();
    let comparer = Comparer::new(&contract, NonZeroUsize::MIN);
    let read = |file: &str| comparer.read(Input::Csv(file.as_bytes())).unwrap();
    comparer.compare(&read(previous), &read(current))
}

fn compare(previous: &[Sale], current: &[Sale]) -> Drift {
    compare_with(CONTRACT, &csv(previous), &csv(current))
}

fn only(drift: Drift) -> (String, Change) {
    let in_columns = drift.columns.into_iter().flat_map(|column| {
        let name = column.name;
        let changes = column.changes.into_iter();
        changes.map(move |change| (name.clone(), change))
    });
    let in_file = drift.changes.into_iter();
    let mut changes: Vec<(String, Change)> = in_file
        .map(|change| ("file".to_owned(), change))
        .chain(in_columns)
        .collect();
    assert_eq!(changes.len(), 1, "{changes:#?}");
    changes.remove(0)
}

fn pair<T>(previous: T, current: T) -> Pair<T> {
    Pair { previous, current }
}

fn share(count: u64, of: u64) -> Share {
    Share { count, of }
}

fn listed(values: &ValueShares) -> Vec<(&str, Pair<Share>)> {
    let values = values.largest.iter();
    values
        .map(|value| (value.value.as_str(), value.shares))
        .collect()
}

#[test]
fn a_store_that_disappears_is_one_change() {
    let current: Vec<Sale> = sales(1_000)
        .into_iter()
        .filter(|sale| sale.store != 4)
        .collect();
    let (column, change) = only(compare(&sales(1_000), &current));
    let Change::Gone(values) = change else {
        panic!("{change:?}")
    };
    assert_eq!(column, "store");
    assert_eq!(
        listed(&values),
        [("4", pair(share(200, 1_000), share(0, 800)))]
    );
    assert_eq!((values.count, values.total), (1, values.largest[0].shares));
}

#[test]
fn prices_in_cents_are_a_movement_and_not_a_list_of_new_values() {
    let current = changed(1_000, |sale| {
        if sale.store == 2 {
            sale.price = sale.price.replace('.', "");
        }
    });
    let (column, change) = only(compare(&sales(1_000), &current));
    let Change::Moved(movement) = change else {
        panic!("{change:?}")
    };
    assert_eq!(column, "price");
    assert!(!movement.is_length);
    assert_eq!(movement.limit, Limit::Below("150".into()));
    let expected = pair(share(1_000, 1_000), share(800, 1_000));
    assert_eq!(movement.shares, expected);
}

#[test]
fn a_different_mix_lists_the_values_that_moved_most() {
    let current = changed(1_000, |sale| {
        if sale.store == 5 && sale.number % 10 == 4 {
            sale.store = 1;
        }
    });
    let (_, change) = only(compare(&sales(1_000), &current));
    let Change::Divided { moved, values } = change else {
        panic!("{change:?}")
    };
    assert!((moved - 0.1).abs() < 1e-9);
    assert_eq!(values.count, 5);
    let expected = [
        ("1", pair(share(200, 1_000), share(300, 1_000))),
        ("5", pair(share(200, 1_000), share(100, 1_000))),
    ];
    assert_eq!(listed(&values)[..2], expected);
}

#[test]
fn counts_cells_that_became_empty_or_unreadable() {
    let current = changed(1_000, |sale| {
        if sale.number % 20 > 16 {
            sale.note = "";
        }
    });
    let (column, change) = only(compare(&sales(1_000), &current));
    assert_eq!(column, "note");
    assert_eq!(
        change,
        Change::Empty(pair(share(750, 1_000), share(900, 1_000)))
    );

    let current = changed(1_000, |sale| {
        if sale.number % 10 == 3 {
            sale.price.push('x');
        }
    });
    let (column, change) = only(compare(&sales(1_000), &current));
    assert_eq!(column, "price");
    assert_eq!(
        change,
        Change::Unreadable(pair(share(0, 1_000), share(100, 1_000)))
    );
}

#[test]
fn a_date_far_from_the_others_changes_the_period() {
    let mut current = csv(&sales(1_000));
    current.push_str("1000,2062-07-01,1,1.50,\n");
    let drift = compare_with(CONTRACT, &csv(&sales(1_000)), &current);
    let (column, change) = only(drift);
    assert_eq!(column, "day");
    assert_eq!(change, Change::Period(pair(28, 13_150)));

    let next_month = csv(&sales(1_000)).replace("2026-07", "2026-08");
    assert!(compare_with(CONTRACT, &csv(&sales(1_000)), &next_month).is_stable());
}

#[test]
fn notices_the_same_rows_even_in_another_order() {
    let mut current = sales(300);
    current.reverse();
    assert_eq!(only(compare(&sales(300), &current)).1, Change::SameRows);

    let allowed = format!("[compare]\nsame_rows = \"allow\"\n{CONTRACT}");
    assert!(compare_with(&allowed, &csv(&sales(300)), &csv(&current)).is_stable());

    current[7].note = "Gift";
    assert!(compare(&sales(300), &current).is_stable());
}

#[test]
fn compares_the_number_of_rows_with_a_limit_and_with_chance() {
    let change = |previous, current| {
        let drift = compare(&sales(previous), &sales(current));
        drift.changes.first().cloned()
    };
    assert_eq!(change(1_000, 700), Some(Change::Rows(pair(1_000, 700))));
    assert_eq!(change(1_000, 701), None);
    assert_eq!(change(1_000, 1_300), Some(Change::Rows(pair(1_000, 1_300))));
    assert_eq!(change(10, 16), None);
    assert_eq!(change(0, 100), Some(Change::Rows(pair(0, 100))));
    assert_eq!(change(100, 0), Some(Change::Rows(pair(100, 0))));
    assert_eq!(change(0, 0), None);
}

#[test]
fn follows_the_limits_written_in_the_contract() {
    let previous = csv(&changed(1_000, |sale| sale.note = "gift"));
    let current = csv(&changed(1_000, |sale| {
        sale.note = if sale.store == 4 { "" } else { "gift" };
    }));
    let change = Change::Empty(pair(share(0, 1_000), share(200, 1_000)));
    let strict = format!("[compare]\nempty = 20\n{CONTRACT}");
    assert_eq!(only(compare_with(&strict, &previous, &current)).1, change);

    let tolerant = format!("[compare]\nempty = 20.1\n{CONTRACT}");
    assert!(compare_with(&tolerant, &previous, &current).is_stable());

    let ignored = format!("[compare]\nsame_rows = \"allow\"\n{CONTRACT}compare = false\n");
    assert!(compare_with(&ignored, &previous, &current).is_stable());
}

#[test]
fn a_column_in_only_one_of_the_files_is_a_change() {
    let previous = csv(&sales(300));
    let current = previous.replace(",note\n", ",notes\n");
    for (files, side) in [
        ((&previous, &current), Side::Current),
        ((&current, &previous), Side::Previous),
    ] {
        let (column, change) = only(compare_with(
            &format!("[compare]\nsame_rows = \"allow\"\n{CONTRACT}"),
            files.0,
            files.1,
        ));
        assert_eq!(column, "note");
        assert!(
            matches!(&change, Change::NotIn { file, problem: ColumnProblem::Missing { .. } } if *file == side),
            "{change:?}"
        );
    }
}

#[test]
fn a_file_that_cannot_be_read_to_the_end_is_not_compared() {
    let contract = Contract::parse(CONTRACT).unwrap();
    let comparer = Comparer::new(&contract, NonZeroUsize::MIN);
    let broken = format!("{}5,2026-07-01,1,1.50,\"gift\n", csv(&sales(3)));
    let error = comparer.read(Input::Csv(broken.as_bytes())).unwrap_err();
    assert!(
        matches!(error, CompareError::Stopped(Stop::UnclosedQuote(_))),
        "{error}"
    );
}

#[test]
fn csv_and_parquet_with_the_same_rows_are_the_same() {
    let sales = sales(700);
    let columns = [
        (
            "sale",
            Values::Whole(sales.iter().map(|sale| Some(sale.number as i64)).collect()),
        ),
        (
            "day",
            Values::Days(
                sales
                    .iter()
                    .map(|sale| Some(20_634 + sale.day as i32))
                    .collect(),
            ),
        ),
        (
            "store",
            Values::Whole(sales.iter().map(|sale| Some(sale.store as i64)).collect()),
        ),
        (
            "price",
            Values::Cents(
                sales
                    .iter()
                    .map(|sale| sale.price.replace('.', "").parse().ok())
                    .collect(),
            ),
        ),
        (
            "note",
            Values::Text(
                sales
                    .iter()
                    .map(|sale| Some(sale.note.to_owned()).filter(|note| !note.is_empty()))
                    .collect(),
            ),
        ),
    ];
    let path = write_parquet("compared.parquet", &columns, 250);
    let contract = Contract::parse(CONTRACT).unwrap();
    let comparer = Comparer::new(&contract, NonZeroUsize::new(2).unwrap());
    let previous = comparer.read(Input::Csv(csv(&sales).as_bytes())).unwrap();
    let current = comparer.read(open(Path::new(&path)).unwrap()).unwrap();
    let drift = comparer.compare(&previous, &current);
    for column in &drift.columns {
        assert_eq!(column.summaries.previous, column.summaries.current);
    }
    assert_eq!(only(drift).1, Change::SameRows);
}

fn random_sales(random: &mut Random, rows: usize, stores: usize) -> String {
    let mut file = HEADER.to_owned();
    for sale in 0..rows {
        let day = 1 + random.below(28);
        let store = 1 + random.below(stores);
        let price = 100 + random.below(50) * random.below(200);
        let note = ["", "gift", "fragile", "call first", "leave at the door"][random.below(5)];
        writeln!(
            file,
            "{sale},2026-07-{day:02},{store},{}.{:02},{note}",
            price / 100,
            price % 100
        )
        .unwrap();
    }
    file
}

#[test]
fn chance_alone_is_rarely_a_change() {
    let mut random = Random::new(0x5851_F42D_4C95_7F2D);
    let mut alarms = 0;
    for _ in 0..100 {
        for rows in [20, 100, 400] {
            let [previous, current] = [0; 2].map(|_| random_sales(&mut random, rows, 30));
            alarms += usize::from(!compare_with(CONTRACT, &previous, &current).is_stable());
        }
    }
    assert!(alarms <= 6, "{alarms} of 300");

    for _ in 0..30 {
        let previous = random_sales(&mut random, 2_000, 30);
        let current = random_sales(&mut random, 2_000, 29);
        let (column, change) = only(compare_with(CONTRACT, &previous, &current));
        assert_eq!(column, "store");
        assert!(matches!(&change, Change::Gone(values) if values.largest[0].value == "30"));
    }
}
