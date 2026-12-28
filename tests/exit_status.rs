#![allow(clippy::unwrap_used)]

#[path = "support/program.rs"]
mod program;
mod support;

use std::process::{Output, Stdio};

use program::{run, sheetguard, stderr, stdout};
use serde_json::Value;
use support::temporary;

const SALES: [&str; 3] = ["check", "-c", "examples/sales.toml"];
const GOOD: &str = "examples/sales_ok.csv";
const BROKEN: &str = "examples/sales_broken.csv";
const RECEIPTS: [&str; 3] = ["compare", "-c", "examples/receipts.toml"];
const MONDAY: &str = "examples/receipts_july_06.csv";
const NEXT_MONDAY: &str = "examples/receipts_july_13.csv";
const ABSENT: &str = "examples/absent.csv";

fn status(output: &Output) -> i32 {
    output.status.code().unwrap()
}

#[test]
fn agrees_with_the_status_in_the_report() {
    let page = temporary("page.csv", b"<html>expired</html>");
    let page = page.to_str().unwrap();
    let warned = temporary("warned.csv", b"id\n10\n");
    let warned = warned.to_str().unwrap();
    let lenient = temporary(
        "lenient.toml",
        b"[[column]]\nname = \"id\"\ntype = \"integer\"\nmax = 9\nseverity = \"warning\"\n",
    );
    let lenient = ["check", "-c", lenient.to_str().unwrap()];
    for (command, files, expected, word) in [
        (SALES, &[GOOD][..], 0, "passed"),
        (lenient, &[warned], 0, "warned"),
        (SALES, &[BROKEN], 1, "failed"),
        (SALES, &[page], 1, "failed"),
        (SALES, &[GOOD, BROKEN], 1, "failed"),
        (SALES, &[ABSENT, BROKEN], 2, "not-checked"),
        (SALES, &["examples"], 2, "not-checked"),
        (RECEIPTS, &[MONDAY, NEXT_MONDAY], 1, "changed"),
        (RECEIPTS, &[MONDAY, page], 2, "not-compared"),
        (RECEIPTS, &[ABSENT, MONDAY], 2, "not-compared"),
    ] {
        let output = run(&[&command, files, &["--format", "json"]].concat());
        assert_eq!(status(&output), expected, "{files:?}");
        let report: Value = serde_json::from_str(&stdout(&output)).unwrap();
        assert_eq!(report["status"], word, "{files:?}");
        assert_eq!(stderr(&output).is_empty(), expected < 2, "{files:?}");
    }
}

#[test]
fn does_not_depend_on_who_reads_the_messages() {
    for (file, expected) in [(GOOD, 0), (BROKEN, 1), (ABSENT, 2)] {
        let mut child = sheetguard(&[&SALES[..], &[file]].concat())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        drop(child.stdout.take());
        drop(child.stderr.take());
        assert_eq!(child.wait().unwrap().code(), Some(expected), "{file}");
    }
}

#[test]
fn a_panic_of_the_parquet_library_is_a_verdict_and_not_a_crash() {
    const COLUMN_START: usize = 1_269;
    let mut table = std::fs::read("examples/stock.parquet").unwrap();
    table[COLUMN_START] = 0xFF;
    let path = temporary("contradiction.parquet", &table);
    let output = run(&["check", "-c", "examples/stock.toml", path.to_str().unwrap()]);
    assert_eq!((status(&output), stderr(&output)), (1, String::new()));
    assert!(
        stdout(&output).contains("cannot be read: its parts contradict each other"),
        "{}",
        stdout(&output)
    );
}

#[cfg(unix)]
mod on_unix {
    use std::path::Path;
    use std::process::Command;

    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn a_report_that_does_not_fit_on_the_disk_is_not_a_success() {
        let full = || std::fs::File::options().write(true).open("/dev/full");
        for command in [&SALES[..], &["infer"]] {
            let args = [command, &[GOOD]].concat();
            let output = sheetguard(&args).stdout(full().unwrap()).output().unwrap();
            assert_eq!(status(&output), 2, "{command:?}");
            assert!(stderr(&output).starts_with("error: standard output: "));
            let silent = sheetguard(&args)
                .stdout(full().unwrap())
                .stderr(full().unwrap())
                .status();
            assert_eq!(silent.unwrap().code(), Some(2), "{command:?}");
        }

        let report = Path::new(env!("CARGO_TARGET_TMPDIR")).join("full.json");
        let _ = std::fs::remove_file(&report);
        std::os::unix::fs::symlink("/dev/full", &report).unwrap();
        let report = report.to_str().unwrap();
        let output = run(&[&SALES[..], &[GOOD, "--output", report]].concat());
        assert_eq!(status(&output), 2);
        assert!(stderr(&output).starts_with(&format!("error: {report}: ")));
    }

    #[test]
    fn the_example_script_moves_each_delivery_to_its_place() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("inbox");
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir(&folder).unwrap();
        for file in [GOOD, BROKEN] {
            let name = Path::new(file).file_name().unwrap();
            std::fs::copy(root.join(file), folder.join(name)).unwrap();
        }
        let program = Path::new(env!("CARGO_BIN_EXE_sheetguard"));
        let old_path = std::env::var("PATH").unwrap();
        let path = format!("{}:{old_path}", program.parent().unwrap().display());
        let receive = |file: &str| {
            let script = Command::new(root.join("examples/receive.sh"))
                .args([root.join("examples/sales.toml").to_str().unwrap(), file])
                .current_dir(&folder)
                .env("PATH", &path)
                .output();
            script.unwrap().status.code()
        };
        let script = std::fs::read_to_string(root.join("examples/receive.sh")).unwrap();
        let guide = std::fs::read_to_string(root.join("docs/pipelines.md")).unwrap();
        assert!(guide.contains(&script[script.find("status=0").unwrap()..]));

        assert_eq!(receive("sales_ok.csv"), Some(0));
        assert_eq!(receive("sales_broken.csv"), Some(0));
        assert_eq!(receive("sales_late.csv"), Some(2));
        let mut moved: Vec<String> = ["accepted", "rejected"]
            .into_iter()
            .flat_map(|place| std::fs::read_dir(folder.join(place)).unwrap())
            .map(|entry| entry.unwrap().path())
            .map(|path| path.strip_prefix(&folder).unwrap().display().to_string())
            .collect();
        moved.sort();
        assert_eq!(
            moved,
            [
                "accepted/sales_ok.csv",
                "rejected/sales_broken.csv",
                "rejected/sales_broken.csv.html"
            ]
        );
    }
}
