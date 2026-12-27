use std::fs::File;
use std::io::{self, BufReader, Write};

use sheetguard::{InferError, infer, open, stream};

use super::arguments::InferArgs;
use super::error::CliError;
use super::{PASSED, is_standard_input, name_of, print};

pub fn run(args: &InferArgs, out: &mut impl Write) -> Result<u8, CliError> {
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
    match &args.output {
        Some(path) => File::create_new(path)
            .and_then(|mut file| file.write_all(contract.as_bytes()))
            .map_err(|source| CliError::file(path, source))?,
        None => print(out, |out| out.write_all(contract.as_bytes()))?,
    }
    Ok(PASSED)
}
