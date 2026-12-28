mod cli;

use std::panic;
use std::process::ExitCode;

use clap::Parser;

use cli::arguments::{Cli, Command};

fn main() -> ExitCode {
    panic::set_hook(Box::new(cli::report_panic));
    let command = Cli::parse().command;
    ExitCode::from(cli::finish(|out| match &command {
        Command::Check(args) => cli::check::run(args, out),
        Command::Compare(args) => cli::compare::run(args, out),
        Command::Infer(args) => cli::infer::run(args, out),
    }))
}
