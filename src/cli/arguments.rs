use std::num::NonZeroUsize;
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use sheetguard::{Format, Options};

pub const MIB: usize = 1024 * 1024;
const THREADS: &str = "Threads to use, instead of one for each processor";

#[derive(Debug, Parser)]
#[command(version, about = "Check CSV and Parquet files against a data contract")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    #[command(
        about = "Check files and list every rule they break",
        after_help = "Exit status: 0 when every file meets the contract, 1 when one does not, 2 when the contract, a file or a reference could not be used, or a report could not be written."
    )]
    Check(CheckArgs),
    #[command(
        about = "Write a first contract from a file known to be good",
        after_help = "The whole file is read. The result is a draft: review it before using it. Exit status: 0 when the contract was written, 2 when it was not."
    )]
    Infer(InferArgs),
    #[command(
        about = "Show what changed between two deliveries of the same file",
        after_help = "The contract says how to read the files and how much change is normal; its rules are not checked. Exit status: 0 when nothing important changed, 1 when something did, 2 when the files could not be compared or a report could not be written."
    )]
    Compare(CompareArgs),
}

#[derive(Debug, Args)]
pub struct CheckArgs {
    #[arg(
        required = true,
        help = "CSV or Parquet files to check, or - to read CSV from standard input"
    )]
    pub files: Vec<PathBuf>,
    #[arg(short, long, help = "TOML contract the files must meet")]
    pub contract: PathBuf,
    #[command(flatten)]
    pub outputs: OutputArgs,
    #[arg(
        short,
        long,
        default_value_t = Options::default().samples,
        help = "Failing lines to show for each broken rule"
    )]
    pub samples: usize,
    #[arg(
        short,
        long = "reference",
        value_name = "NAME=FILE",
        value_parser = read_reference_file,
        help = "File to use for a reference, instead of the one in the contract"
    )]
    pub references: Vec<ReferenceFile>,
    #[arg(long, help = "Treat warnings as errors")]
    pub strict: bool,
    #[arg(short, long, value_name = "N", help = THREADS)]
    pub threads: Option<NonZeroUsize>,
    #[arg(
        long,
        value_name = "MIB",
        default_value_t = Options::default().key_memory / MIB,
        help = "Memory for the values of unique columns; the rest goes to temporary files"
    )]
    pub key_memory: usize,
}

#[derive(Debug, Args)]
pub struct CompareArgs {
    #[arg(help = "The delivery that was right, or - to read CSV from standard input")]
    pub previous: PathBuf,
    #[arg(help = "The new delivery, or - to read CSV from standard input")]
    pub current: PathBuf,
    #[arg(short, long, help = "TOML contract of both files")]
    pub contract: PathBuf,
    #[command(flatten)]
    pub outputs: OutputArgs,
    #[arg(short, long, value_name = "N", help = THREADS)]
    pub threads: Option<NonZeroUsize>,
}

#[derive(Debug, Args)]
pub struct InferArgs {
    #[arg(help = "CSV or Parquet file to learn from, or - to read CSV from standard input")]
    pub file: PathBuf,
    #[arg(
        short,
        long,
        value_name = "CONTRACT",
        help = "New file for the contract, instead of standard output"
    )]
    pub output: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct OutputArgs {
    #[arg(
        short,
        long,
        value_enum,
        default_value_t = FormatName::Text,
        help = "Format of the report on standard output"
    )]
    pub format: FormatName,
    #[arg(
        short,
        long,
        value_name = "FILE",
        value_parser = read_output_file,
        help = "Also write the report to a file ending in .json, .xml (JUnit) or .html; can be repeated"
    )]
    pub output: Vec<OutputFile>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum FormatName {
    Text,
    Json,
    Junit,
    Html,
}

impl From<FormatName> for Format {
    fn from(name: FormatName) -> Self {
        match name {
            FormatName::Text => Self::Text,
            FormatName::Json => Self::Json,
            FormatName::Junit => Self::Junit,
            FormatName::Html => Self::Html,
        }
    }
}

#[derive(Debug, Clone)]
pub struct OutputFile {
    pub path: PathBuf,
    pub format: Format,
}

fn read_output_file(text: &str) -> Result<OutputFile, &'static str> {
    let path = PathBuf::from(text);
    let extension = path.extension().and_then(|extension| extension.to_str());
    let format = match extension.map(str::to_ascii_lowercase).as_deref() {
        Some("json") => Format::Json,
        Some("xml") => Format::Junit,
        Some("html" | "htm") => Format::Html,
        _ => return Err("the name must end in .json, .xml or .html"),
    };
    Ok(OutputFile { path, format })
}

#[derive(Debug, Clone)]
pub struct ReferenceFile {
    pub name: String,
    pub path: PathBuf,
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
