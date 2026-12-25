use std::fs::File;
use std::io;

use crate::check::Terms;
use crate::check::rows::{RowChecker, SourceRow};
use crate::contract::{FileRules, TypeName};
use crate::layout::{Binding, ColumnProblem, Layout};
use crate::report::{Location, Report, Stop};
use crate::row::{Row, Value};
use crate::rules::Violation;
use crate::table::{Batch, Cell, StoredType, Table, TableError};

pub fn check_parquet(
    file: File,
    terms: Terms,
    visit: impl FnMut(&Row),
    report: &mut Report,
) -> io::Result<()> {
    match check_table(file, terms, visit, report) {
        Ok(()) => Ok(()),
        Err(TableError::Io(error)) => Err(error),
        Err(TableError::Unreadable(problem)) => {
            report.stop = Some(Stop::BrokenParquet(problem));
            Ok(())
        }
    }
}

fn check_table(
    file: File,
    terms: Terms,
    mut visit: impl FnMut(&Row),
    report: &mut Report,
) -> Result<(), TableError> {
    let contract = terms.contract;
    let table = Table::open(file)?;
    let names: Vec<String> = table
        .fields()
        .iter()
        .map(|field| field.name.clone())
        .collect();
    let layout = Layout::resolve(&names, contract);
    if layout.bindings.is_empty() {
        report.stop = Some(Stop::NoKnownColumn);
        return Ok(());
    }
    report.columns = layout.problems;
    let (bindings, others): (Vec<Binding>, Vec<Binding>) =
        layout.bindings.into_iter().partition(|binding| {
            let field = &table.fields()[binding.field];
            let expected = contract.columns[binding.column].type_name;
            field.is_readable() && accepts(expected, &field.stored)
        });
    report
        .columns
        .extend(others.into_iter().map(|binding| ColumnProblem::OtherType {
            name: names[binding.field].clone(),
            position: binding.field + 1,
            found: table.fields()[binding.field].stored.clone(),
            expected: contract.columns[binding.column].type_name,
        }));

    let fields: Vec<usize> = bindings.iter().map(|binding| binding.field).collect();
    let mut checker = RowChecker::new(terms, &names, &bindings);
    let outcome = table.read(&fields, |batch| {
        for index in 0..batch.rows {
            let source = TableRow {
                batch,
                fields: &fields,
                index,
            };
            report.rows += 1;
            checker.start_row();
            for (&binding, cells) in bindings.iter().zip(&batch.columns) {
                let cell = read_cell(&cells[index], &contract.file);
                checker.check_cell(binding, cell, &source);
            }
            checker.finish_row(&source);
            visit(checker.row());
        }
    });
    report.findings = checker.into_findings();
    outcome
}

fn accepts(expected: TypeName, stored: &StoredType) -> bool {
    use StoredType::{Boolean, Date, Datetime, Decimal, FloatingPoint, Nothing, Text, WholeNumber};
    match expected {
        TypeName::Text => matches!(stored, Text | Boolean | Nothing),
        TypeName::Integer => matches!(stored, WholeNumber | Nothing),
        TypeName::Decimal => matches!(stored, Decimal | FloatingPoint | WholeNumber | Nothing),
        TypeName::Date => matches!(stored, Date | Nothing),
        TypeName::Datetime => matches!(stored, Datetime | Nothing),
    }
}

fn read_cell<'a>(cell: &'a Cell, file: &FileRules) -> Result<Option<Value<'a>>, Violation> {
    Ok(cell.value()?.filter(|value| match value {
        Value::Text(text) => !file.is_empty(text),
        _ => true,
    }))
}

struct TableRow<'a> {
    batch: &'a Batch,
    fields: &'a [usize],
    index: usize,
}

impl SourceRow for TableRow<'_> {
    fn location(&self, _: Option<usize>) -> Location {
        Location::row(self.batch.first_row + self.index as u64)
    }

    fn shown(&self, field: usize) -> String {
        self.fields
            .iter()
            .position(|other| *other == field)
            .map(|column| self.batch.columns[column][self.index].shown().into_owned())
            .unwrap_or_default()
    }
}
