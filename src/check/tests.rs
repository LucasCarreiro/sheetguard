use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;

use super::*;
use crate::contract::Contract;

const CONTRACT: &str = r#"
[file]
delimiter = ";"
decimal_separator = ","
null_values = ["-"]
final_newline = true

[[column]]
name = "sale"
type = "text"
pattern = 'S\d+'
unique = true

[[column]]
name = "store"
type = "integer"
max = 9

[[column]]
name = "sold"
type = "date"
format = "DD/MM/YYYY"

[[column]]
name = "price"
type = "decimal"
required = false
max_decimals = 2

[[column]]
name = "note"
type = "text"
required = false
max_length = 6
severity = "warning"

[[unique]]
columns = ["store", "sold"]

[[rule]]
when = "store > 5"
check = "price > 1"

[[reference]]
name = "stores"
columns = ["store"]
key = ["id"]
contract = "stores.toml"
"#;

const HEADER: &str = "sale;store;sold;price;note";
const STORES: &str = "[[column]]\nname = \"id\"\ntype = \"integer\"\nunique = true\n";

fn row() -> impl Strategy<Value = String> {
    let store = select(vec!["1", "2", "3", "7", "8", "12", "x", "-"]);
    let price = select(vec!["0,5", "1", "2,50", "2.50", "3,999", "", "-"]);
    let note = select(vec![
        "",
        "ok",
        "too long",
        "\"a;b\"",
        "\"a\nb\"",
        "\"\"\"q\"\"\"",
        "5\" pipe",
        "\"x\" y",
        "a;b",
        "a\0",
        "\u{e9}",
    ]);
    let sale = (0..50, store, 1..29, price, note).prop_map(|(sale, store, day, price, note)| {
        format!("S{sale};{store};{day:02}/03/2026;{price};{note}")
    });
    prop_oneof![20 => sale, 1 => Just(String::new()), 1 => Just(HEADER.to_owned())]
}

fn document() -> impl Strategy<Value = String> {
    let ending = select(vec!["\n", "\r\n", "\r"]);
    let last = select(vec![
        "",
        "",
        "",
        "S1;1;\"01/03/2026;1;",
        "S2;2;02/03/2026;1;ok",
    ]);
    (vec(row(), 0..60), ending, last).prop_map(|(rows, ending, last)| {
        let rows: String = rows.iter().map(|row| format!("{row}{ending}")).collect();
        format!("{ending}{HEADER}{ending}{rows}{last}")
    })
}

proptest! {
    #[test]
    fn the_report_does_not_depend_on_how_the_work_is_divided(
        document in document(),
        samples in 0..4_usize,
    ) {
        let contract = Contract::parse(CONTRACT).unwrap();
        let stores = Contract::parse(STORES).unwrap();
        let profiler = Fingerprinter::default();
        let check = |threads: usize, block_bytes: usize| {
            let options = Options {
                samples,
                threads: NonZeroUsize::new(threads).unwrap(),
                ..Options::default()
            };
            let load = |reference: &Reference| {
                let ids = Input::Csv(&b"id\n1\n2\n7\n8\n"[..]);
                KeySet::read(ids, &stores, reference, options)
            };
            let checker = Checker::new(contract.clone(), options, load).unwrap();
            let terms = Terms {
                profiler: Some(&profiler),
                ..checker.terms()
            };
            let checked = csv_file::check_csv(document.as_bytes(), terms, block_bytes).unwrap();
            (checked.report, checked.profile)
        };
        let expected = check(1, BLOCK_BYTES);
        for (threads, block_bytes) in [(1, 1), (1, 50), (2, 1), (3, 90), (4, 400)] {
            let found = check(threads, block_bytes);
            prop_assert_eq!(&found, &expected, "{} threads, blocks of {}", threads, block_bytes);
        }
    }
}

struct BreaksAfter<'a>(&'a [u8]);

impl io::Read for BreaksAfter<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self.0.read(buffer)? {
            0 => Err(io::Error::other("the disk is gone")),
            read => Ok(read),
        }
    }
}

#[test]
fn a_read_error_after_many_blocks_is_never_a_verdict() {
    let contract = Contract::parse(STORES).unwrap();
    let rows: String = (0..500).map(|id| format!("{id}\n")).collect();
    let file = format!("id\n{rows}");
    for threads in [1, 3] {
        let options = Options {
            threads: NonZeroUsize::new(threads).unwrap(),
            ..Options::default()
        };
        let none = |_: &Reference| Err("no reference expected");
        let checker = Checker::new(contract.clone(), options, none).unwrap();
        let disk = io::BufReader::new(BreaksAfter(file.as_bytes()));
        let error = csv_file::check_csv(disk, checker.terms(), 64).unwrap_err();
        assert_eq!(error.to_string(), "the disk is gone");
    }
}
