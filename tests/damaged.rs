#![allow(clippy::unwrap_used)]

mod support;

use sheetguard::{Checker, Contract, Options, Report, Rule, Stop, infer, open, stream};
use support::{summary, temporary};

const CONTRACT: &str = r#"
[file]
final_newline = true

[[column]]
name = "sku"
type = "text"

[[column]]
name = "units"
type = "integer"
"#;

fn check(contract: &str, file: impl AsRef<[u8]>) -> Report {
    let contract = Contract::parse(contract).unwrap();
    let checker = Checker::new(contract, Options::default(), |_| Err("no reference")).unwrap();
    checker.check(stream(file.as_ref()).unwrap()).unwrap()
}

fn problems(file: impl AsRef<[u8]>) -> Vec<(String, Rule, Vec<u64>)> {
    summary(&check(CONTRACT, file))
}

fn rows(rule: Rule, lines: &[u64]) -> (String, Rule, Vec<u64>) {
    ("rows".to_owned(), rule, lines.to_vec())
}

fn notes(file: impl AsRef<[u8]>) -> Vec<Option<String>> {
    let findings = check(CONTRACT, file).findings.into_iter();
    let samples = findings.flat_map(|finding| finding.samples);
    samples.map(|sample| sample.note).collect()
}

fn reason_not_to_learn_from(file: impl AsRef<[u8]>) -> String {
    let refused = infer(stream(file.as_ref()).unwrap()).unwrap_err();
    refused.to_string()
}

#[test]
fn names_the_format_of_a_file_that_is_not_csv() {
    let utf16: Vec<u8> = "sku,units\n"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    for (start, expected) in [
        (
            &b"PK\x03\x04\x14\0"[..],
            "the file is a ZIP archive, such as an Excel workbook (.xlsx)",
        ),
        (
            b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1",
            "the file is an old Office document, such as an Excel workbook (.xls)",
        ),
        (b"\x1F\x8B\x08\0", "the file is compressed with gzip"),
        (b"\x28\xB5\x2F\xFD", "the file is compressed with Zstandard"),
        (b"%PDF-1.7\n", "the file is a PDF document"),
        (
            b"\xEF\xBB\xBF\r\n<!DOCTYPE html>\n",
            "the file is a web page",
        ),
        (b"<HTML>\n", "the file is a web page"),
        (
            b"<?xml version=\"1.0\"?><Error>",
            "the file is an XML document",
        ),
        (
            b"[\n  { \"error\": \"expired\" }\n]",
            "the file is a JSON document",
        ),
        (
            &[0; 4096],
            "the file starts with null bytes, as if it had never been written",
        ),
    ] {
        let stop = check(CONTRACT, start).stop;
        assert_eq!(stop.map(|stop| stop.to_string()).as_deref(), Some(expected));
        assert_eq!(reason_not_to_learn_from(start), expected);
    }
    let stop = check(CONTRACT, utf16).stop;
    assert!(matches!(stop, Some(Stop::Utf16(_))), "{stop:?}");
}

#[test]
fn does_not_mistake_a_table_for_another_format() {
    for header in ["<b>", "PK", "{id}", "[x]", "%PDF", "html"] {
        let contract = format!("[[column]]\nname = '{header}'\ntype = \"text\"\n");
        assert!(check(&contract, format!("{header}\nx\n")).passed());
    }
}

#[test]
fn a_cut_file_says_where_it_ends() {
    assert_eq!(problems("sku,units\na,12\n"), []);
    assert_eq!(
        problems("sku,units\na,12\nb,1"),
        [rows(Rule::FinalNewline, &[3])]
    );
    assert_eq!(
        problems("sku,units\n\"a\nb\",1"),
        [rows(Rule::FinalNewline, &[3])]
    );
    let half_a_row = "sku,units\na,12\nb";
    assert_eq!(problems(half_a_row), [rows(Rule::FieldCount, &[3])]);
    let note = "1 field, the file ends here without a line break";
    assert_eq!(notes(half_a_row), [Some(note.to_owned())]);
}

#[test]
fn the_end_of_the_file_only_matters_when_the_contract_says_so() {
    let without_the_option = CONTRACT.replace("final_newline = true", "");
    let file = "sku,units\na,12";
    assert!(check(&without_the_option, file).passed());
    assert!(!check(CONTRACT, file).passed());
    let learned = |file: &str| infer(stream(file.as_bytes()).unwrap()).unwrap().to_string();
    assert!(!learned(file).contains("final_newline"));
    assert!(learned("sku,units\na,12\n").contains("\n[file]\nfinal_newline = true\n"));
}

#[test]
fn null_bytes_are_one_problem_for_each_row() {
    let holes = "\0".repeat(5_000);
    let file = format!("sku,units\na,1\nb\0\0,x\nc,3\n{holes}");
    assert_eq!(problems(&file), [rows(Rule::NullBytes, &[3, 5])]);
    let expected = ["2 null bytes", "5,000 null bytes"].map(|note| Some(note.to_owned()));
    assert_eq!(notes(&file), expected);
    assert_eq!(
        reason_not_to_learn_from(&file),
        "line 3 has null bytes, as if part of the file had never been written"
    );

    let file = format!("sku,units\na,1\n{}", "\0".repeat(5_000_000));
    let stop = check(CONTRACT, file).stop.unwrap();
    assert_eq!(
        stop.to_string(),
        "the row starting at line 3 is too long to be a row and has null bytes, as if it had never been written"
    );
}

#[test]
fn recognizes_two_files_joined_into_one() {
    let file = "sku,units\na,1\n\"sku\",units\nb,2\n";
    assert_eq!(problems(file), [rows(Rule::RepeatedHeader, &[3])]);
    assert_eq!(
        reason_not_to_learn_from(file),
        "line 3 is the header again, as if two files had been joined"
    );
    let marked = "\u{feff}sku,units\na,1\n\u{feff}sku,units\nb,2\n";
    assert_eq!(problems(marked), [rows(Rule::RepeatedHeader, &[3])]);
    assert!(reason_not_to_learn_from(marked).contains("line 3 is the header again"));
    let words = "[[column]]\nname = \"word\"\ntype = \"text\"\n";
    assert!(check(words, "word\nthe\nword\n").passed());
}

#[test]
fn a_header_without_line_breaks_is_refused_and_not_listed() {
    let names: Vec<String> = (0..300_000).map(|index| format!("c{index}")).collect();
    let header = format!("sku,units,{}", names.join(","));
    let expected = Stop::TooManyColumns {
        found: 300_002,
        expected: 2,
    };
    assert_eq!(check(CONTRACT, &header).stop, Some(expected));
    assert_eq!(
        reason_not_to_learn_from(&header),
        "the header has 300,002 columns, line breaks may be missing"
    );
    let quotes = format!("sku,units\n{}\n", "\"a\"b,".repeat(300_000));
    let report = check(CONTRACT, quotes);
    assert_eq!(report.errors(), 300_001);

    let all_allowed = CONTRACT.replace("[file]", "[file]\nextra_columns = \"allow\"");
    let row = format!("a,1{}\n", ",".repeat(300_000));
    assert!(check(&all_allowed, format!("{header}\n{row}")).passed());
}

#[test]
fn a_page_of_parquet_that_does_not_match_its_checksum_is_refused() {
    let mut file = std::fs::read("tests/data/pyarrow_checksums.parquet").unwrap();
    let contract = "[[column]]\nname = \"units\"\ntype = \"integer\"\n";
    let contract = Contract::parse(contract).unwrap();
    let checker = Checker::new(contract, Options::default(), |_| Err("no reference")).unwrap();
    let check = |name: &str, content: &[u8]| {
        let path = temporary(name, content);
        checker.check(open(&path).unwrap()).unwrap()
    };
    assert!(check("intact.parquet", &file).passed());

    let value = 1_010_i32.to_le_bytes();
    let place = file.windows(4).position(|bytes| bytes == value).unwrap();
    file[place] += 1;
    let stop = check("changed.parquet", &file).stop;
    assert!(
        matches!(&stop, Some(Stop::BrokenParquet(reason)) if reason.contains("checksum")),
        "{stop:?}"
    );
}
