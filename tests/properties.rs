#![allow(clippy::unwrap_used)]

#[path = "support/sales.rs"]
mod sales;
mod support;

use std::num::NonZeroUsize;

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::Index;
use roxmltree::Document;
use serde_json::Value;
use sheetguard::{
    CheckRun, CheckedFile, Checker, Contract, Format, Input, Options, Report, infer, stream,
};

use sales::{Findings, any_sale, deliver, good_sale, notation};
use support::summary;

fn checker(contract: &Contract, threads: usize) -> Checker {
    let options = Options {
        samples: usize::MAX,
        threads: NonZeroUsize::new(threads).unwrap(),
        ..Options::default()
    };
    Checker::new(contract.clone(), options, |_| Err("no reference")).unwrap()
}

fn check(contract: &str, file: &[u8]) -> Report {
    let contract = Contract::parse(contract).unwrap();
    checker(&contract, 1).check(Input::Csv(file)).unwrap()
}

fn findings(report: &Report) -> Findings {
    let findings = summary(report).into_iter();
    findings
        .map(|(subject, rule, lines)| ((subject, rule), lines))
        .collect()
}

fn write(contract: &Contract, file: &CheckedFile, format: Format) -> String {
    let run = CheckRun {
        contract,
        contract_name: "sales.toml",
        files: std::slice::from_ref(file),
    };
    let mut out = Vec::new();
    run.write(format, &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

proptest! {
    #[test]
    fn finds_every_defect_and_nothing_else(
        notation in notation(),
        sales in vec(any_sale(), 1..20),
    ) {
        let delivery = deliver(notation, &sales);
        let report = check(&delivery.contract, &delivery.file);
        prop_assert_eq!(report.rows, sales.len() as u64);
        prop_assert_eq!(&report.columns, &[]);
        prop_assert_eq!(&report.stop, &None);
        prop_assert_eq!(findings(&report), delivery.expected);
        let defects = sales.iter().filter(|sale| sale.defect.is_some()).count();
        prop_assert_eq!(report.errors(), defects as u64);
    }

    #[test]
    fn a_file_cut_inside_a_row_never_passes(
        notation in notation(),
        sales in vec(good_sale(), 1..5),
        cuts in vec(any::<Index>(), 1..10),
    ) {
        let delivery = deliver(notation, &sales);
        let checker = checker(&Contract::parse(&delivery.contract).unwrap(), 1);
        let ends_a_row = |cut: usize| delivery.row_ends.contains(&cut);
        let cuts = cuts.iter().map(|cut| cut.index(delivery.file.len()));
        for cut in cuts.chain(delivery.row_ends.iter().copied()) {
            let report = checker.check(Input::Csv(&delivery.file[..cut])).unwrap();
            let is_whole = ends_a_row(cut) || notation.ending == "\r\n" && ends_a_row(cut + 1);
            prop_assert_eq!(report.passed(), is_whole, "{} bytes: {:#?}", cut, report);
        }
    }

    #[test]
    fn any_damage_gives_a_verdict_and_reports_that_can_be_read(
        notation in notation(),
        sales in vec(any_sale(), 0..12),
        damage in vec((any::<Index>(), any::<u8>(), 0..4_usize), 1..5),
    ) {
        let mut delivery = deliver(notation, &sales);
        for (place, byte, removed) in damage {
            let start = place.index(delivery.file.len());
            let end = delivery.file.len().min(start + removed);
            delivery.file.splice(start..end, [byte]);
        }
        let contract = Contract::parse(&delivery.contract).unwrap();
        let input = || stream(delivery.file.as_slice()).unwrap();
        let report = checker(&contract, 1).check(input()).unwrap();
        prop_assert_eq!(&report, &checker(&contract, 3).check(input()).unwrap());

        let status = if report.passed() { "passed" } else { "failed" };
        let file = CheckedFile { name: "sales.csv".to_owned(), outcome: Ok(report) };
        let json: Value = serde_json::from_str(&write(&contract, &file, Format::Json)).unwrap();
        prop_assert_eq!(&json["status"], status);
        let junit = write(&contract, &file, Format::Junit);
        let document = Document::parse(&junit);
        prop_assert!(document.is_ok(), "{:?}\n{}", document, junit);
        let failures = junit.matches("<failure").count();
        prop_assert_eq!(failures > 0, status == "failed");
        write(&contract, &file, Format::Html);

        if let Ok(draft) = infer(input()) {
            let draft = draft.to_string();
            let report = checker(&Contract::parse(&draft).unwrap(), 1).check(input()).unwrap();
            prop_assert!(report.passed(), "{}\n{:#?}", draft, report);
        }
    }
}
