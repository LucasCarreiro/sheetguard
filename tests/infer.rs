#![allow(clippy::unwrap_used, clippy::panic)]

mod support;

use sheetguard::{Checker, Contract, Input, Options, Report, infer};
use support::Random;

const PLAIN: &str = "[file]\nfinal_newline = true";

fn draft(input: impl AsRef<[u8]>) -> String {
    infer(Input::Csv(input.as_ref())).unwrap().to_string()
}

fn problem(input: impl AsRef<[u8]>) -> String {
    infer(Input::Csv(input.as_ref())).unwrap_err().to_string()
}

fn check(contract: &str, input: &[u8]) -> Report {
    let parsed = Contract::parse(contract).unwrap_or_else(|error| panic!("{error}\n{contract}"));
    let checker = Checker::new(parsed, Options::default(), |_| Err("no reference")).unwrap();
    checker.check(Input::Csv(input)).unwrap()
}

fn file_section(contract: &str) -> &str {
    let start = contract.find("[file]").unwrap_or(contract.len());
    let end = contract.find("\n[[column]]").unwrap();
    contract[start.min(end)..end].trim_end()
}

fn column<'a>(contract: &'a str, name: &str) -> &'a str {
    let title = format!("[[column]]\nname = \"{name}\"\n");
    let (_, rest) = contract
        .split_once(&title)
        .unwrap_or_else(|| panic!("no column {name} in\n{contract}"));
    rest.split_once("\n[[").map_or(rest, |(own, _)| own).trim()
}

#[test]
fn writes_the_notation_of_the_file_and_the_type_of_each_column() {
    let contract = draft(
        "code;sold on;amount;units;when\n\
         A-1;25/03/2026;1.249,90;12;2026-03-25 10:00\n\
         A-2;01/03/2026;3,50;1.200;2026-03-25 10:01\n\
         A-3;02/03/2026;-;7;2026-03-25 10:02\n",
    );
    assert_eq!(
        file_section(&contract),
        "[file]\ndelimiter = \";\"\ndecimal_separator = \",\"\nthousands_separator = \".\"\nnull_values = [\"-\"]\nfinal_newline = true"
    );
    assert_eq!(
        column(&contract, "code"),
        "type = \"text\"\npattern = 'A-\\d'"
    );
    assert_eq!(
        column(&contract, "sold on"),
        "type = \"date\"\nformat = \"DD/MM/YYYY\"\n# min = 2026-03-01\n# max = 2026-03-25"
    );
    assert_eq!(
        column(&contract, "amount"),
        "type = \"decimal\"\nmax_decimals = 2\nrequired = false # empty in 1 of 3 rows\n# min = 3.50\n# max = 1249.90"
    );
    assert_eq!(
        column(&contract, "units"),
        "type = \"integer\"\n# min = 7\n# max = 1200"
    );
    assert_eq!(
        column(&contract, "when"),
        "type = \"datetime\"\nformat = \"YYYY-MM-DD hh:mm\"\n# min = 2026-03-25T10:00:00\n# max = 2026-03-25T10:02:00"
    );
}

#[test]
fn keeps_codes_as_text() {
    let contract = draft("zip,ean,amount\n01310,7891000100103,10\n99999,7891000100110,25\n");
    assert!(column(&contract, "zip").starts_with("type = \"text\""));
    assert!(column(&contract, "ean").starts_with("type = \"text\""));
    assert!(column(&contract, "amount").starts_with("type = \"integer\""));
}

#[test]
fn says_when_day_and_month_cannot_be_told_apart() {
    let doubt = "# Check the order: every value could also be MM/DD/YYYY.";
    let contract = draft("sold\n05/03/2026\n07/04/2026\n");
    assert!(column(&contract, "sold").contains(doubt), "{contract}");
    assert!(column(&contract, "sold").contains("format = \"DD/MM/YYYY\""));

    let contract = draft("sold,sent\n05/03/2026,05/28/2026\n07/04/2026,07/05/2026\n");
    for name in ["sold", "sent"] {
        let column = column(&contract, name);
        assert!(column.contains("format = \"MM/DD/YYYY\""), "{contract}");
        assert!(!column.contains("# Check"), "{contract}");
    }
}

#[test]
fn says_when_decimal_and_thousands_cannot_be_told_apart() {
    let doubt = "# Check the separators: \"1.250\" was read as 1.250, but it could also be 1250.";
    let contract = draft("weight\n1.250\n3.500\n");
    assert!(file_section(&contract).contains(doubt), "{contract}");

    let contract = draft("weight,price\n1.250,0.99\n3.500,7.10\n");
    assert_eq!(file_section(&contract), PLAIN, "{contract}");

    let contract = draft("weight;price\n1.250;0,99\n3.500;7,10\n");
    assert!(!contract.contains("# Check"), "{contract}");
    assert!(column(&contract, "weight").starts_with("type = \"integer\""));
}

#[test]
fn turns_only_repeated_choices_into_a_list() {
    let mut file = "status,city,flag\n".to_owned();
    for row in 0..30 {
        let status = ["open", "sent"][row % 2];
        let city = if row == 7 { "Oakdale" } else { "Milford" };
        file.push_str(&format!("{status},{city},yes\n"));
    }
    let contract = draft(&file);
    assert_eq!(
        column(&contract, "status"),
        "type = \"text\"\none_of = [\"open\", \"sent\"]"
    );
    assert_eq!(
        column(&contract, "city"),
        "type = \"text\"\n# max_length = 7"
    );
    assert_eq!(
        column(&contract, "flag"),
        "type = \"text\"\n# max_length = 3"
    );
}

#[test]
fn marks_the_first_identifier_as_unique_when_there_are_enough_rows() {
    let rows = |count: usize| {
        let rows = (1..=count).map(|row| format!("{},{row},{}\n", row % 3, 100 + row));
        format!("store,id,total\n{}", rows.collect::<String>())
    };
    let contract = draft(rows(20));
    assert_eq!(contract.matches("unique = true").count(), 1);
    assert!(column(&contract, "id").contains("unique = true"));
    assert!(!draft(rows(19)).contains("unique"));
    assert!(
        !draft(rows(20) + "1,20,121\n")
            .contains("column]]\nname = \"id\"\ntype = \"integer\"\nunique")
    );
}

#[test]
fn tells_missing_values_from_words() {
    let contract = draft("country,price\nNA,1\nBR,NA\nNA,3\n");
    assert!(file_section(&contract).contains("null_values = [\"NA\"]"));
    assert!(column(&contract, "country").contains("required = false # empty in 2 of 3 rows"));

    let contract = draft("street,price\n05 Main,1\nNA,2\n12 Oak,3\n");
    assert_eq!(file_section(&contract), PLAIN, "{contract}");

    let contract = draft("country,price\nNA,1\nBR,\nPT,3\n");
    assert_eq!(file_section(&contract), PLAIN, "{contract}");
    assert!(!column(&contract, "country").contains("required"));
}

#[test]
fn describes_a_column_without_values() {
    let contract = draft("id,note\n1,\n2,NULL\n");
    assert_eq!(
        column(&contract, "note"),
        "type = \"text\"\nrequired = false # empty in 2 of 2 rows"
    );
}

#[test]
fn recognizes_windows_1252() {
    let contract = draft(b"cidade;uf\nS\xE3o Paulo;SP\nBel\xE9m;PA\n");
    assert_eq!(
        file_section(&contract),
        "[file]\ndelimiter = \";\"\nencoding = \"windows-1252\"\nfinal_newline = true"
    );
    assert!(column(&contract, "cidade").contains("# max_length = 9"));
}

#[test]
fn refuses_to_learn_from_a_broken_file() {
    for (input, expected) in [
        (&b""[..], "the file is empty"),
        (b"a,b\n", "the file has no rows to learn from"),
        (b"\xFF\xFEa\0", "the file is UTF-16, which is not supported"),
        (b"a,b,a\n1,2,3\n", "columns 1 and 3 are both called `a`"),
        (
            b"a,b\n1,2\n3\n4,5\n",
            "the header has 2 fields and line 3 has 1",
        ),
        (
            b"a,b\n1,\"2\"x\n",
            "line 2, column 2: text after the closing quote",
        ),
        (
            b"a,b\n1,\"2\n",
            "the quote opened at line 2, column 2 is never closed",
        ),
        (
            b"a\n\xC3\xA9\n\xE9\n",
            "line 2 only makes sense as UTF-8 and line 3 is not UTF-8",
        ),
        (b"a\n\x81\n", "line 2: byte 0x81 is not valid Windows-1252"),
    ] {
        assert_eq!(problem(input), expected);
    }
}

#[test]
fn quotes_names_and_values_that_toml_could_misread() {
    let contract = draft("\"a \"\"b\"\" \\ c\",\"two\nlines\"\nx,\"tab\there\"\n");
    let report = check(&contract, b"\"a \"\"b\"\" \\ c\",\"two\nlines\"\nx,y\n");
    assert!(report.passed(), "{contract}\n{report:#?}");
}

fn random_cell(random: &mut Random, style: usize) -> String {
    let number = random.below(2_000_000);
    let day = random.below(28) + 1;
    let month = random.below(12) + 1;
    match style {
        0 => number.to_string(),
        1 => format!("{},{:02}", number / 100, number % 100),
        2 => format!("{}.{:03}", 1 + number % 999, random.below(1_000)),
        3 => format!("{day:02}/{month:02}/2026"),
        4 => format!("{month:02}/{day:02}/2026 {:02}:00", random.below(24)),
        5 => format!("SO-{number:07}"),
        6 => format!("{:03}", random.below(1_000)),
        7 => ["open", "sent", "lost"][random.below(3)].to_owned(),
        8 => format!("2026{month:02}{day:02}"),
        9 => format!("-{}.{}", number % 90, random.below(100)),
        10 => ["1 234", "+5", "7", "1,234.5", "9e3"][random.below(5)].to_owned(),
        11 => format!("78910001{:05}", random.below(100_000)),
        _ => ["S\u{e3}o Jos\u{e9}", "a \"b\" c", " x ", "1", "\\N x"][random.below(5)].to_owned(),
    }
}

fn random_file(random: &mut Random) -> String {
    let gaps = ["", "NULL", "NA", " - ", "None", "-"];
    let styles: Vec<(usize, usize)> = (0..=random.below(5))
        .map(|_| (random.below(13), random.below(3)))
        .collect();
    let mut file = String::new();
    for index in 0..styles.len() {
        file.push_str(if index > 0 { ";" } else { "" });
        file.push_str(&format!("c{index}"));
    }
    for _ in 0..=random.below(60) {
        file.push('\n');
        for (index, &(style, gappy)) in styles.iter().enumerate() {
            let cell = if gappy == 0 && random.below(4) == 0 {
                gaps[random.below(gaps.len())].to_owned()
            } else {
                random_cell(random, style)
            };
            file.push_str(if index > 0 { ";" } else { "" });
            file.push_str(&format!("\"{}\"", cell.replace('"', "\"\"")));
        }
    }
    file.push_str(["", "\n"][random.below(2)]);
    file
}

#[test]
fn a_file_always_meets_the_contract_written_from_it() {
    let mut random = Random::new(0x5EED);
    for _ in 0..600 {
        let file = random_file(&mut random);
        let contract = draft(&file);
        let report = check(&contract, file.as_bytes());
        assert!(report.passed(), "{file}\n\n{contract}\n{report:#?}");

        let with_limits: String = contract
            .lines()
            .map(|line| match line.strip_prefix("# ") {
                Some(option) if option.contains(" = ") => option,
                _ => line,
            })
            .flat_map(|line| [line, "\n"])
            .collect();
        let report = check(&with_limits, file.as_bytes());
        assert!(report.passed(), "{file}\n\n{with_limits}\n{report:#?}");
    }
}
