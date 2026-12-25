use std::path::PathBuf;

use serde::Deserialize;
use toml::Spanned;

use super::source::{Located, located};
use super::{Column, ContractProblem, KeyPart, Reference, RowRule, Severity, Unique, find_column};
use crate::condition::Condition;

type Names = Spanned<Vec<Spanned<String>>>;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawUnique {
    columns: Names,
    #[serde(default)]
    severity: Severity,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawReference {
    name: Spanned<String>,
    columns: Names,
    key: Option<Names>,
    contract: PathBuf,
    file: Option<PathBuf>,
    #[serde(default)]
    severity: Severity,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawRule {
    check: Spanned<String>,
    when: Option<Spanned<String>>,
    message: Option<Spanned<String>>,
    #[serde(default)]
    severity: Severity,
}

impl RawUnique {
    pub fn build(self, columns: &[Column]) -> Result<Unique, Located> {
        Ok(Unique {
            columns: resolve(&self.columns, columns)?,
            severity: self.severity,
        })
    }
}

impl RawReference {
    pub fn build(self, columns: &[Column]) -> Result<Reference, Located> {
        let own = resolve(&self.columns, columns)?;
        let names = self.key.as_ref().unwrap_or(&self.columns);
        reject_repeated(names)?;
        if names.get_ref().len() != own.len() {
            return Err(located(names.span(), ContractProblem::KeyLength));
        }
        let key = names
            .get_ref()
            .iter()
            .zip(&own)
            .map(|(name, &column)| KeyPart {
                name: name.get_ref().clone(),
                value_type: columns[column].value_type(),
            })
            .collect();
        Ok(Reference {
            name: not_blank("name", self.name)?,
            contract: self.contract,
            file: self.file,
            columns: own,
            key,
            severity: self.severity,
        })
    }
}

impl RawRule {
    pub fn build(self, columns: &[Column]) -> Result<RowRule, Located> {
        let check = compile("check", &self.check, columns)?;
        let when = match &self.when {
            Some(when) => Some(compile("when", when, columns)?),
            None => None,
        };
        let mut used = check.columns().to_vec();
        for &column in when.iter().flat_map(Condition::columns) {
            if !used.contains(&column) {
                used.push(column);
            }
        }
        let message = match self.message {
            Some(message) => Some(not_blank("message", message)?),
            None => None,
        };
        Ok(RowRule {
            check,
            when,
            message,
            columns: used,
            severity: self.severity,
        })
    }
}

fn compile(
    option: &'static str,
    source: &Spanned<String>,
    columns: &[Column],
) -> Result<Condition, Located> {
    Condition::compile(source.get_ref(), columns)
        .map_err(|error| located(source.span(), ContractProblem::Expression { option, error }))
}

fn not_blank(option: &'static str, text: Spanned<String>) -> Result<String, Located> {
    if text.get_ref().trim().is_empty() {
        return Err(located(text.span(), ContractProblem::Blank(option)));
    }
    Ok(text.into_inner())
}

fn resolve(names: &Names, columns: &[Column]) -> Result<Vec<usize>, Located> {
    if names.get_ref().is_empty() {
        return Err(located(names.span(), ContractProblem::Blank("columns")));
    }
    reject_repeated(names)?;
    names
        .get_ref()
        .iter()
        .map(|name| {
            find_column(columns, name.get_ref())
                .map_err(|unknown| located(name.span(), unknown.into()))
        })
        .collect()
}

fn reject_repeated(names: &Names) -> Result<(), Located> {
    for (index, name) in names.get_ref().iter().enumerate() {
        if names.get_ref()[..index].contains(name) {
            return Err(located(
                name.span(),
                ContractProblem::RepeatedColumn(name.get_ref().clone()),
            ));
        }
    }
    Ok(())
}
