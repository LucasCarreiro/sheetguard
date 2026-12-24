use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use sheetguard::{
    Checker, Contract, ContractError, KeySet, Options, Reference, ReferenceError, Report, render,
};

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
        after_help = "Exit status: 0 when every file meets the contract, 1 when one does not, 2 when the contract, a file or a reference could not be used."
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
    Unreadable { path: String, source: io::Error },
    #[error("{path}: {source}")]
    Contract { path: String, source: ContractError },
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
    let options = Options {
        samples: args.samples,
        strict: args.strict,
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
        read_keys(reference, &file, &folder.join(reference.contract()))
    })
}

fn read_keys(reference: &Reference, file: &Path, contract: &Path) -> Result<KeySet, CliError> {
    let rules = read_contract(contract)?;
    let input = open(file).map_err(|source| unreadable(file, source))?;
    let name = reference.name().to_owned();
    KeySet::read(input, &rules, reference).map_err(|error| match error {
        ReferenceError::Io(source) => unreadable(file, source),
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

fn check_file(path: &Path, checker: &Checker) -> Result<Report, CliError> {
    let report = if is_standard_input(path) {
        checker.check(io::stdin().lock())
    } else {
        open(path).and_then(|input| checker.check(input))
    };
    report.map_err(|source| unreadable(path, source))
}

fn open(path: &Path) -> io::Result<impl BufRead + use<>> {
    Ok(BufReader::with_capacity(BUFFER_BYTES, File::open(path)?))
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
