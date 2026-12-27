use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;

use sheetguard::Format;

use super::arguments::OutputArgs;
use super::error::CliError;

pub struct Outputs(Vec<Output>);

struct Output {
    path: PathBuf,
    format: Format,
    file: File,
}

impl Outputs {
    pub fn create(args: &OutputArgs) -> Result<Self, CliError> {
        let mut outputs: Vec<Output> = Vec::with_capacity(args.output.len());
        for wanted in &args.output {
            if outputs.iter().any(|output| output.path == wanted.path) {
                let path = wanted.path.display().to_string();
                return Err(CliError::RepeatedOutput(path));
            }
            outputs.push(Output {
                file: File::create(&wanted.path)
                    .map_err(|source| CliError::file(&wanted.path, source))?,
                path: wanted.path.clone(),
                format: wanted.format,
            });
        }
        Ok(Self(outputs))
    }

    pub fn write(
        self,
        write: impl Fn(Format, &mut dyn Write) -> io::Result<()>,
    ) -> Result<(), CliError> {
        for Output { path, format, file } in self.0 {
            let mut out = BufWriter::new(file);
            write(format, &mut out)
                .and_then(|()| out.flush())
                .map_err(|source| CliError::file(&path, source))?;
        }
        Ok(())
    }
}
