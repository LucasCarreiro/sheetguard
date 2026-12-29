#![allow(clippy::unwrap_used)]

#[path = "support/program.rs"]
mod program;

use std::path::{Path, PathBuf};

use program::{run, stdout};
use sheetguard::Contract;

struct Document {
    path: PathBuf,
    text: String,
}

impl Document {
    fn read(path: PathBuf) -> Self {
        let text = std::fs::read_to_string(&path).unwrap();
        Self { path, text }
    }

    fn blocks(&self, language: &str) -> impl Iterator<Item = &str> {
        let blocks = self.text.split("```").skip(1).step_by(2);
        blocks.filter_map(move |block| block.strip_prefix(language)?.strip_prefix('\n'))
    }

    fn links(&self) -> impl Iterator<Item = &str> {
        let links = self.text.split("](").skip(1);
        links
            .filter_map(|link| Some(link.split_once(')')?.0))
            .filter(|link| !link.starts_with("http"))
    }

    fn anchors(&self) -> Vec<String> {
        let prose = self.text.split("```").step_by(2);
        let lines = prose.flat_map(str::lines);
        lines
            .filter(|line| line.starts_with('#'))
            .map(|title| anchor(title.trim_start_matches('#').trim()))
            .collect()
    }
}

fn anchor(title: &str) -> String {
    let is_kept = |letter: &char| letter.is_alphanumeric() || matches!(letter, ' ' | '-' | '_');
    let letters = title.chars().filter(is_kept);
    let letters = letters.map(|letter| if letter == ' ' { '-' } else { letter });
    letters.flat_map(char::to_lowercase).collect()
}

fn files_in(folder: &str, extension: &str) -> Vec<PathBuf> {
    let files = std::fs::read_dir(folder).unwrap();
    files
        .map(|file| file.unwrap().path())
        .filter(|path| path.extension().is_some_and(|found| found == extension))
        .collect()
}

fn documents() -> Vec<Document> {
    let mut paths = files_in("docs", "md");
    paths.push("README.md".into());
    paths.into_iter().map(Document::read).collect()
}

#[test]
fn every_command_prints_what_the_documents_show() {
    let mut commands = 0;
    for document in documents() {
        for block in document.blocks("console") {
            for shown in block.split("$ sheetguard ").skip(1) {
                let (command, expected) = shown.split_once('\n').unwrap();
                let args: Vec<&str> = command.split_whitespace().collect();
                let printed = stdout(&run(&args));
                assert_eq!(printed, expected, "{}: {command}", document.path.display());
                commands += 1;
            }
        }
    }
    assert!(commands >= 6, "only {commands} commands were found");
}

#[test]
fn every_part_of_a_report_comes_from_a_real_one() {
    let orders = ["check", "-c", "examples/orders.toml", "examples/orders.csv"];
    let receipts = [
        "compare",
        "-c",
        "examples/receipts.toml",
        "examples/receipts_july_06.csv",
        "examples/receipts_july_13.csv",
    ];
    let print = |args: &[&str], format| stdout(&run(&[args, &["-f", format]].concat()));
    let reports = [
        print(&orders, "json"),
        print(&orders, "junit"),
        print(&receipts, "json"),
    ];
    let guide = Document::read("docs/reports.md".into());
    let shown: Vec<&str> = guide.blocks("json").chain(guide.blocks("xml")).collect();
    assert!(shown.len() >= 4);
    for block in shown {
        assert!(
            reports.iter().any(|report| report.contains(block)),
            "nothing prints this:\n{block}"
        );
    }
}

#[test]
fn every_contract_is_an_example_or_can_be_read() {
    let examples: Vec<String> = files_in("examples", "toml")
        .into_iter()
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect();
    let column = "[[column]]\nname = \"any\"\ntype = \"text\"\n";
    for document in documents() {
        for block in document.blocks("toml") {
            let is_example = examples.iter().any(|example| example.contains(block));
            let contract = Contract::parse(&format!("{block}\n{column}"));
            assert!(
                is_example || contract.is_ok(),
                "{}: {contract:?}\n{block}",
                document.path.display()
            );
        }
    }
}

#[test]
fn every_link_leads_somewhere() {
    for document in documents() {
        let folder = document.path.parent().unwrap_or(Path::new(""));
        for link in document.links() {
            let (path, title) = link.split_once('#').unwrap_or((link, ""));
            let target = if path.is_empty() {
                document.path.clone()
            } else {
                folder.join(path)
            };
            let place = format!("{} links to {link}", document.path.display());
            assert!(target.exists(), "{place}");
            if !title.is_empty() {
                let anchors = Document::read(target).anchors();
                assert!(anchors.iter().any(|anchor| anchor == title), "{place}");
            }
        }
    }
}
