mod cli;

use std::io;
use std::process::ExitCode;

use clap::Parser;

use cli::NOT_CHECKED;
use cli::arguments::{Cli, Command};

fn main() -> ExitCode {
    let mut out = io::stdout().lock();
    let result = match Cli::parse().command {
        Command::Check(args) => cli::check::run(&args, &mut out),
        Command::Compare(args) => cli::compare::run(&args, &mut out),
        Command::Infer(args) => cli::infer::run(&args, &mut out),
    };
    match result {
        Ok(status) => ExitCode::from(status),
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(NOT_CHECKED)
        }
    }
}
