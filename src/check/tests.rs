use super::*;
use crate::contract::Contract;

const CONTRACT: &str = r#"
[file]
delimiter = ";"
decimal_separator = ","
null_values = ["-"]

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

const STORES: &str = "[[column]]\nname = \"id\"\ntype = \"integer\"\nunique = true\n";

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }

    fn pick<'a>(&mut self, choices: &[&'a str]) -> &'a str {
        choices[self.below(choices.len())]
    }

    fn document(&mut self) -> String {
        let ending = self.pick(&["\n", "\r\n", "\r"]);
        let mut document = format!("{ending}sale;store;sold;price;note{ending}");
        for _ in 0..self.below(60) {
            let sale = self.below(50);
            let store = self.pick(&["1", "2", "3", "7", "8", "12", "x", "-"]);
            let day = 1 + self.below(28);
            let price = self.pick(&["0,5", "1", "2,50", "2.50", "3,999", "", "-"]);
            let note = self.pick(&[
                "",
                "ok",
                "too long",
                "\"a;b\"",
                "\"a\nb\"",
                "\"\"\"q\"\"\"",
                "5\" pipe",
                "\"x\" y",
                "a;b",
                "\u{e9}",
            ]);
            document += &format!("S{sale};{store};{day:02}/03/2026;{price};{note}{ending}");
            if self.below(12) == 0 {
                document += ending;
            }
        }
        if self.below(5) == 0 {
            document += "S1;1;\"01/03/2026;1;";
        }
        document
    }
}

#[test]
fn the_report_does_not_depend_on_how_the_work_is_divided() {
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let contract = Contract::parse(CONTRACT).unwrap();
    let stores = Contract::parse(STORES).unwrap();
    let profiler = Fingerprinter::default();
    let (mut findings, mut stops) = (0, 0);
    for _ in 0..300 {
        let document = random.document();
        let samples = random.below(4);
        let check = |threads: usize, block_bytes: usize| {
            let options = Options {
                samples,
                threads: NonZeroUsize::new(threads).unwrap(),
                ..Options::default()
            };
            let load = |reference: &Reference| {
                KeySet::read(
                    Input::Csv(&b"id\n1\n2\n7\n8\n"[..]),
                    &stores,
                    reference,
                    options,
                )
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
        findings += expected.0.findings.len();
        stops += usize::from(expected.0.stop.is_some());
        for (threads, block_bytes) in [(1, 1), (1, 50), (2, 1), (3, 90), (4, 400)] {
            assert_eq!(
                check(threads, block_bytes),
                expected,
                "{threads} threads, blocks of {block_bytes}: {document:?}"
            );
        }
    }
    assert!(findings > 1_000 && stops > 30);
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
