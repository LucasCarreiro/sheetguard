#![allow(dead_code)]

use std::process::{Command, Output};

pub fn sheetguard(args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sheetguard"));
    command.current_dir(env!("CARGO_MANIFEST_DIR")).args(args);
    command
}

pub fn run(args: &[&str]) -> Output {
    sheetguard(args).output().unwrap()
}

pub fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}
