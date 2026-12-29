use std::io::{self, BufReader, Write};
use std::path::Path;
use std::slice;

use sheetguard::{
    CheckRun, CheckedFile, Checker, Contract, Format, KeySet, Options, Reference, ReferenceError,
    Report, open, stream,
};

use super::arguments::{CheckArgs, MIB, ReferenceFile};
use super::error::CliError;
use super::outputs::Outputs;
use super::{
    FAILED, NOT_CHECKED, PASSED, complain, is_standard_input, name_of, print, read_contract,
};

pub fn run(args: &CheckArgs, out: &mut impl Write) -> Result<u8, CliError> {
    let streams = args.files.iter().filter(|path| is_standard_input(path));
    if streams.count() > 1 {
        return Err(CliError::OneStandardInput);
    }
    let outputs = Outputs::create(&args.outputs)?;
    let contract = read_contract(&args.contract)?;
    let checker = prepare(args, contract.clone())?;
    let contract_name = args.contract.to_string_lossy();
    let format = args.outputs.format.into();
    let run = CheckRun {
        contract: &contract,
        contract_name: &contract_name,
        files: &[],
    };

    let mut status = PASSED;
    let mut has_printed = false;
    let mut files = Vec::with_capacity(args.files.len());
    for path in &args.files {
        let outcome = check_file(path, &checker).map_err(|error| error.to_string());
        let file = CheckedFile {
            name: name_of(path).into_owned(),
            outcome,
        };
        match &file.outcome {
            Err(reason) => {
                complain(format_args!("{}: {reason}", file.name));
                status = NOT_CHECKED;
            }
            Ok(report) => {
                if !report.passed() {
                    status = status.max(FAILED);
                }
                if format == Format::Text {
                    print(out, |out| {
                        if has_printed {
                            writeln!(out)?;
                        }
                        let files = slice::from_ref(&file);
                        CheckRun { files, ..run }.write(format, out)
                    })?;
                    has_printed = true;
                }
            }
        }
        files.push(file);
    }
    let run = CheckRun {
        files: &files,
        ..run
    };
    if format != Format::Text {
        print(out, |out| run.write(format, out))?;
    }
    outputs.write(|format, out| run.write(format, out))?;
    Ok(status)
}

fn prepare(args: &CheckArgs, contract: Contract) -> Result<Checker, CliError> {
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
    let input = open(file).map_err(|source| CliError::file(file, source))?;
    let name = reference.name().to_owned();
    KeySet::read(input, &rules, reference, options).map_err(|error| match error {
        ReferenceError::Io(source) => CliError::file(file, source),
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

fn check_file(path: &Path, checker: &Checker) -> io::Result<Report> {
    if is_standard_input(path) {
        stream(BufReader::new(io::stdin())).and_then(|input| checker.check(input))
    } else {
        open(path).and_then(|input| checker.check(input))
    }
}
