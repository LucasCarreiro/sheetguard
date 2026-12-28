use std::io::{self, BufReader, Write};
use std::path::Path;

use sheetguard::{CompareError, CompareRun, Comparer, Delivery, Drift, Options, open, stream};

use super::arguments::CompareArgs;
use super::error::CliError;
use super::outputs::Outputs;
use super::{
    FAILED, NOT_CHECKED, PASSED, complain, is_standard_input, name_of, print, read_contract,
};

pub fn run(args: &CompareArgs, out: &mut impl Write) -> Result<u8, CliError> {
    if is_standard_input(&args.previous) && is_standard_input(&args.current) {
        return Err(CliError::OneStandardInput);
    }
    let outputs = Outputs::create(&args.outputs)?;
    let contract = read_contract(&args.contract)?;
    let threads = args.threads.unwrap_or(Options::default().threads);
    let outcome = compare(&Comparer::new(&contract, threads), args);
    let status = match &outcome {
        Ok(drift) if drift.is_stable() => PASSED,
        Ok(_) => FAILED,
        Err(reason) => {
            complain(format_args!("{reason}"));
            NOT_CHECKED
        }
    };
    let run = CompareRun {
        contract_name: &args.contract.to_string_lossy(),
        previous_name: &name_of(&args.previous),
        current_name: &name_of(&args.current),
        outcome: outcome.as_ref().map_err(String::as_str),
    };
    print(out, |out| run.write(args.outputs.format.into(), out))?;
    outputs.write(|format, out| run.write(format, out))?;
    Ok(status)
}

fn compare(comparer: &Comparer, args: &CompareArgs) -> Result<Drift, String> {
    let read = |path| read(comparer, path).map_err(|error| format!("{}: {error}", name_of(path)));
    let previous = read(&args.previous)?;
    let current = read(&args.current)?;
    Ok(comparer.compare(&previous, &current))
}

fn read(comparer: &Comparer, path: &Path) -> Result<Delivery, CompareError> {
    if is_standard_input(path) {
        comparer.read(stream(BufReader::new(io::stdin()))?)
    } else {
        comparer.read(open(path)?)
    }
}
