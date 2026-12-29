pub mod arguments;
pub mod check;
pub mod compare;
pub mod infer;

mod error;
mod outputs;

use std::borrow::Cow;
use std::fmt;
use std::io::{self, BufWriter, StdoutLock, Write};
use std::panic::{self, AssertUnwindSafe, PanicHookInfo};
use std::path::Path;

use error::CliError;
use sheetguard::{Contract, is_panic_contained};

pub const PASSED: u8 = 0;
pub const FAILED: u8 = 1;
pub const NOT_CHECKED: u8 = 2;

pub fn finish(run: impl FnOnce(&mut StdoutLock) -> Result<u8, CliError>) -> u8 {
    let result = panic::catch_unwind(AssertUnwindSafe(|| run(&mut io::stdout().lock())));
    match result {
        Ok(Ok(status)) => status,
        Ok(Err(error)) => {
            complain(format_args!("{error}"));
            NOT_CHECKED
        }
        Err(_) => NOT_CHECKED,
    }
}

pub fn report_panic(info: &PanicHookInfo) {
    if !is_panic_contained() {
        complain(format_args!("this is a defect of sheetguard, {info}"));
    }
}

fn complain(problem: fmt::Arguments) {
    let is_unsafe = |letter: char| letter.is_control() && !matches!(letter, '\n' | '\t');
    let problem = problem.to_string().replace(is_unsafe, "\u{fffd}");
    let _ = writeln!(io::stderr(), "error: {problem}");
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way_of_ending_has_a_status() {
        assert_eq!(finish(|_| Ok(FAILED)), FAILED);
        assert_eq!(finish(|_| Err(CliError::OneStandardInput)), NOT_CHECKED);
        assert_eq!(finish(|_| panic!("a defect")), NOT_CHECKED);
    }
}
