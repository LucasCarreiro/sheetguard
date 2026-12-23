use std::fs::File;
use std::io::{self, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use sheetguard::{Contract, ContractError, Options, Report, check, render};

const PASSED: u8 = 0;
const FAILED: u8 = 1;
const NOT_CHECKED: u8 = 2;
const BUFFER_BYTES: usize = 64 * 1024;

#[derive(Debug, Parser)]
#[command(version, about = "Check CSV files against a data contract")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    #[command(
        about = "Check files and list every rule they break",
        after_help = "Exit status: 0 when every file meets the contract, 1 when one does not, 2 when a file or the contract could not be read."
    )]
    Check(CheckArgs),
}

#[derive(Debug, Args)]
struct CheckArgs {
    #[arg(required = true, help = "CSV files to check, or - for standard input")]
    files: Vec<PathBuf>,
    #[arg(short, long, help = "TOML contract the files must meet")]
    contract: PathBuf,
    #[arg(
        short,
        long,
        default_value_t = Options::default().samples,
        help = "Failing lines to show for each broken rule"
    )]
    samples: usize,
}

#[derive(Debug, thiserror::Error)]
enum CliError {
    #[error("{path}: {source}")]
    Unreadable { path: String, source: io::Error },
    #[error("{path}: {source}")]
    Contract { path: String, source: ContractError },
}

fn main() -> ExitCode {
    let Command::Check(args) = Cli::parse().command;
    match run(&args, &mut io::stdout().lock()) {
        Ok(status) => ExitCode::from(status),
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(NOT_CHECKED)
        }
    }
}

fn run(args: &CheckArgs, out: &mut impl Write) -> Result<u8, CliError> {
    let contract = read_contract(&args.contract)?;
    let options = Options {
        samples: args.samples,
    };
    let mut status = PASSED;
    let mut output_closed = false;
    for (index, path) in args.files.iter().enumerate() {
        match check_file(path, &contract, options) {
            Err(error) => {
                eprintln!("error: {error}");
                status = NOT_CHECKED;
            }
            Ok(report) => {
                if !report.passed() {
                    status = status.max(FAILED);
                }
                if !output_closed {
                    output_closed = print(out, index > 0, path, &args.contract, &report).is_err();
                }
            }
        }
    }
    Ok(status)
}

fn print(
    out: &mut impl Write,
    separate: bool,
    file: &Path,
    contract: &Path,
    report: &Report,
) -> io::Result<()> {
    if separate {
        writeln!(out)?;
    }
    let file = if is_standard_input(file) {
        "standard input".into()
    } else {
        file.to_string_lossy()
    };
    render(out, &file, &contract.to_string_lossy(), report)?;
    out.flush()
}

fn read_contract(path: &Path) -> Result<Contract, CliError> {
    let source = std::fs::read_to_string(path).map_err(|source| unreadable(path, source))?;
    Contract::parse(&source).map_err(|source| CliError::Contract {
        path: path.display().to_string(),
        source,
    })
}

fn check_file(path: &Path, contract: &Contract, options: Options) -> Result<Report, CliError> {
    let report = if is_standard_input(path) {
        check(io::stdin().lock(), contract, options)
    } else {
        File::open(path).and_then(|file| {
            check(
                BufReader::with_capacity(BUFFER_BYTES, file),
                contract,
                options,
            )
        })
    };
    report.map_err(|source| unreadable(path, source))
}

fn is_standard_input(path: &Path) -> bool {
    path == Path::new("-")
}

fn unreadable(path: &Path, source: io::Error) -> CliError {
    CliError::Unreadable {
        path: path.display().to_string(),
        source,
    }
}
