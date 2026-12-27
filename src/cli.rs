pub mod arguments;
pub mod check;
pub mod compare;
pub mod infer;

mod error;
mod outputs;

use std::borrow::Cow;
use std::io::{self, BufWriter, Write};
use std::path::Path;

use error::CliError;
use sheetguard::Contract;

pub const PASSED: u8 = 0;
pub const FAILED: u8 = 1;
pub const NOT_CHECKED: u8 = 2;

fn read_contract(path: &Path) -> Result<Contract, CliError> {
    let source = std::fs::read_to_string(path).map_err(|source| CliError::file(path, source))?;
    Contract::parse(&source).map_err(|source| CliError::Contract {
        path: path.display().to_string(),
        source,
    })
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

fn print(
    out: &mut impl Write,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> Result<(), CliError> {
    let mut out = BufWriter::new(out);
    match write(&mut out).and_then(|()| out.flush()) {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
            Err(CliError::file(Path::new("standard output"), error))
        }
        _ => Ok(()),
    }
}
