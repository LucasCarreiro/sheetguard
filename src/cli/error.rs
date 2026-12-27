use std::io;
use std::path::Path;

use sheetguard::{ContractError, InferError, ReferenceError};

use super::name_of;

#[derive(Debug, thiserror::Error)]
pub enum CliError {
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
    #[error("only one of the files can come from standard input")]
    OneStandardInput,
    #[error("{0}: more than one report would be written to this file")]
    RepeatedOutput(String),
}

impl CliError {
    pub fn file(path: &Path, source: io::Error) -> Self {
        Self::File {
            path: name_of(path).into_owned(),
            source,
        }
    }
}
