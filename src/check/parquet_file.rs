use std::borrow::Cow;
use std::fs::File;
use std::io;

use crate::check::merge::Merger;
use crate::check::plan::Plan;
use crate::check::rows::{Part, RowChecker, SourceRow};
use crate::check::workers::in_order;
use crate::check::{Checked, Terms};
use crate::contract::{FileRules, TypeName};
use crate::layout::{Binding, ColumnProblem, Layout};
use crate::report::{Location, Report, Stop, Unit};
use crate::row::Value;
use crate::rules::Violation;
use crate::table::{Batch, Cell, Slice, StoredType, Table, TableError};

pub fn check_parquet(file: File, terms: Terms) -> io::Result<Checked> {
    let contract = terms.contract;
    let table = match Table::open(file) {
        Ok(table) => table,
        Err(error) => return Ok(Report::from(stop_for(error)?).into()),
    };
    let names: Vec<String> = table
        .fields()
        .iter()
        .map(|field| field.name.clone())
        .collect();
    let layout = Layout::resolve(&names, contract);
    if layout.bindings.is_empty() {
        return Ok(Report::from(Stop::NoKnownColumn).into());
    }
    let mut report = Report {
        columns: layout.problems,
        ..Report::default()
    };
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
    let plan = Plan::new(terms, names, bindings, Unit::Row);
    let mut merger = Merger::new(&plan, report);
    in_order(
        terms.options.threads,
        table.slices(),
        || RowChecker::new(&plan),
        |checker, slice| check_slice(checker, &table, &fields, &slice),
        |part| merger.add(part),
    );
    merger.finish()
}

fn stop_for(error: TableError) -> io::Result<Stop> {
    match error {
        TableError::Io(error) => Err(error),
        TableError::Unreadable(problem) => Ok(Stop::BrokenParquet(problem)),
    }
}

fn check_slice(
    checker: &mut RowChecker,
    table: &Table,
    fields: &[usize],
    slice: &Slice,
) -> io::Result<Part> {
    let plan = checker.plan;
    let file = &plan.terms.contract.file;
    let outcome = table.read_slice(fields, slice, |batch| {
        for index in 0..batch.rows {
            let source = TableRow {
                batch,
                fields,
                index,
            };
            checker.start_row();
            for (&binding, cells) in plan.bindings.iter().zip(&batch.columns) {
                let cell = read_cell(&cells[index], file);
                checker.check_cell(binding, cell, &source);
            }
            checker.finish_row(&source);
        }
    });
    Ok(Part {
        stop: outcome.err().map(stop_for).transpose()?,
        ..checker.take_part()
    })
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

    fn shown(&self, field: usize) -> Cow<'_, str> {
        self.fields
            .iter()
            .position(|other| *other == field)
            .map(|column| self.batch.columns[column][self.index].shown())
            .unwrap_or_default()
    }
}
