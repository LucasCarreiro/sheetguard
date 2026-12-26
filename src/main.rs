use std::borrow::Cow;
use std::fs::File;
use std::io::{self, BufReader, Write};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use sheetguard::{
    Checker, Contract, ContractError, InferError, KeySet, Options, Reference, ReferenceError,
    Report, infer, open, render, stream,
};

const PASSED: u8 = 0;
const FAILED: u8 = 1;
const NOT_CHECKED: u8 = 2;
const MIB: usize = 1024 * 1024;

#[derive(Debug, Parser)]
#[command(version, about = "Check CSV and Parquet files against a data contract")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    #[command(
        about = "Check files and list every rule they break",
        after_help = "Exit status: 0 when every file meets the contract, 1 when one does not, 2 when the contract, a file or a reference could not be used."
    )]
    Check(CheckArgs),
    #[command(
        about = "Write a first contract from a file known to be good",
        after_help = "The whole file is read. The result is a draft: review it before using it. Exit status: 0 when the contract was written, 2 when it was not."
    )]
    Infer(InferArgs),
}

#[derive(Debug, Args)]
struct CheckArgs {
    #[arg(
        required = true,
        help = "CSV or Parquet files to check, or - to read CSV from standard input"
    )]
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
    #[arg(
        short,
        long = "reference",
        value_name = "NAME=FILE",
        value_parser = read_reference_file,
        help = "File to use for a reference, instead of the one in the contract"
    )]
    references: Vec<ReferenceFile>,
    #[arg(long, help = "Treat warnings as errors")]
    strict: bool,
    #[arg(
        short,
        long,
        value_name = "N",
        help = "Threads to use, instead of one for each processor"
    )]
    threads: Option<NonZeroUsize>,
    #[arg(
        long,
        value_name = "MIB",
        default_value_t = Options::default().key_memory / MIB,
        help = "Memory for the values of unique columns; the rest goes to temporary files"
    )]
    key_memory: usize,
}

#[derive(Debug, Args)]
struct InferArgs {
    #[arg(help = "CSV or Parquet file to learn from, or - to read CSV from standard input")]
    file: PathBuf,
    #[arg(
        short,
        long,
        value_name = "CONTRACT",
        help = "New file for the contract, instead of standard output"
    )]
    output: Option<PathBuf>,
}

#[derive(Debug, Clone)]
struct ReferenceFile {
    name: String,
    path: PathBuf,
}

fn read_reference_file(text: &str) -> Result<ReferenceFile, &'static str> {
    match text.split_once('=') {
        Some((name, path)) if !name.is_empty() && !path.is_empty() => Ok(ReferenceFile {
            name: name.to_owned(),
            path: path.into(),
        }),
        _ => Err("expected NAME=FILE, such as stores=stores.csv"),
    }
}

#[derive(Debug, thiserror::Error)]
enum CliError {
    #[error("{path}: {source}")]
    File { path: String, source: io::Error },
    #[error("{path}: {source}")]
    Contract { path: String, source: ContractError },
    #[error("{path}: {source}")]
    NotInferred { path: String, source: InferError },
    #[error("the contract has no reference called `{0}`")]
    UnknownReference(String),
    #[error("reference `{0}` was given more than one file")]
    RepeatedReference(String),
    #[error("reference `{0}` has no file, add --reference {0}=FILE")]
    NoReferenceFile(String),
    #[error("{contract}: {source}, needed by reference `{name}`")]
    ReferenceKey {
        name: String,
        contract: String,
        source: ReferenceError,
    },
    #[error(
        "{file}: does not meet {contract}, so it cannot be used as reference `{name}`; check it on its own to see why"
    )]
    BrokenReference {
        name: String,
        file: String,
        contract: String,
    },
}

fn main() -> ExitCode {
    let mut out = io::stdout().lock();
    let result = match Cli::parse().command {
        Command::Check(args) => check(&args, &mut out),
        Command::Infer(args) => write_contract(&args, &mut out),
    };
    match result {
        Ok(status) => ExitCode::from(status),
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(NOT_CHECKED)
        }
    }
}

fn check(args: &CheckArgs, out: &mut impl Write) -> Result<u8, CliError> {
    let checker = prepare(args)?;
    let mut status = PASSED;
    let mut output_closed = false;
    for (index, path) in args.files.iter().enumerate() {
        match check_file(path, &checker) {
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

fn write_contract(args: &InferArgs, out: &mut impl Write) -> Result<u8, CliError> {
    let draft = if is_standard_input(&args.file) {
        stream(BufReader::new(io::stdin()))
            .map_err(InferError::Io)
            .and_then(infer)
    } else {
        open(&args.file).map_err(InferError::Io).and_then(infer)
    };
    let contract = draft
        .map_err(|source| CliError::NotInferred {
            path: name_of(&args.file).into_owned(),
            source,
        })?
        .to_string();
    let Some(path) = &args.output else {
        let is_written = out
            .write_all(contract.as_bytes())
            .and_then(|()| out.flush());
        return match is_written {
            Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
                Err(file_error(Path::new("standard output"), error))
            }
            _ => Ok(PASSED),
        };
    };
    File::create_new(path)
        .and_then(|mut file| file.write_all(contract.as_bytes()))
        .map_err(|source| file_error(path, source))?;
    Ok(PASSED)
}

fn prepare(args: &CheckArgs) -> Result<Checker, CliError> {
    let contract = read_contract(&args.contract)?;
    for (index, given) in args.references.iter().enumerate() {
        let is_same = |other: &ReferenceFile| other.name == given.name;
        if args.references[..index].iter().any(is_same) {
            return Err(CliError::RepeatedReference(given.name.clone()));
        }
        if !contract
            .references()
            .iter()
            .any(|reference| reference.name() == given.name)
        {
            return Err(CliError::UnknownReference(given.name.clone()));
        }
    }
    let defaults = Options::default();
    let options = Options {
        samples: args.samples,
        strict: args.strict,
        threads: args.threads.unwrap_or(defaults.threads),
        key_memory: args.key_memory.saturating_mul(MIB),
    };
    let folder = args.contract.parent().unwrap_or(Path::new(""));
    Checker::new(contract, options, |reference| {
        let given = args
            .references
            .iter()
            .find(|given| given.name == reference.name());
        let file = match (given, reference.file()) {
            (Some(given), _) => given.path.clone(),
            (None, Some(file)) => folder.join(file),
            (None, None) => return Err(CliError::NoReferenceFile(reference.name().to_owned())),
        };
        read_keys(
            reference,
            &file,
            &folder.join(reference.contract()),
            options,
        )
    })
}

fn read_keys(
    reference: &Reference,
    file: &Path,
    contract: &Path,
    options: Options,
) -> Result<KeySet, CliError> {
    let rules = read_contract(contract)?;
    let input = open(file).map_err(|source| file_error(file, source))?;
    let name = reference.name().to_owned();
    KeySet::read(input, &rules, reference, options).map_err(|error| match error {
        ReferenceError::Io(source) => file_error(file, source),
        ReferenceError::Broken => CliError::BrokenReference {
            name,
            file: file.display().to_string(),
            contract: contract.display().to_string(),
        },
        source @ (ReferenceError::UnknownColumn(_) | ReferenceError::OtherType { .. }) => {
            CliError::ReferenceKey {
                name,
                contract: contract.display().to_string(),
                source,
            }
        }
    })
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
    render(out, &name_of(file), &contract.to_string_lossy(), report)?;
    out.flush()
}

fn read_contract(path: &Path) -> Result<Contract, CliError> {
    let source = std::fs::read_to_string(path).map_err(|source| file_error(path, source))?;
    Contract::parse(&source).map_err(|source| CliError::Contract {
        path: path.display().to_string(),
        source,
    })
}

fn check_file(path: &Path, checker: &Checker) -> Result<Report, CliError> {
    let report = if is_standard_input(path) {
        stream(BufReader::new(io::stdin())).and_then(|input| checker.check(input))
    } else {
        open(path).and_then(|input| checker.check(input))
    };
    report.map_err(|source| file_error(path, source))
}

fn is_standard_input(path: &Path) -> bool {
    path == Path::new("-")
}

fn name_of(path: &Path) -> Cow<'_, str> {
    if is_standard_input(path) {
        "standard input".into()
    } else {
        path.to_string_lossy()
    }
}

fn file_error(path: &Path, source: io::Error) -> CliError {
    CliError::File {
        path: name_of(path).into_owned(),
        source,
    }
}
