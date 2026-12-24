use std::fmt;
use std::ops::Range;

use crate::date::Moment;
use crate::number::Decimal;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueType {
    Text,
    Number,
    Date,
    Datetime,
}

impl ValueType {
    pub fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Number => "a number",
            Self::Date => "a date",
            Self::Datetime => "a date and time",
        }
    }
}

impl fmt::Display for ValueType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value<'a> {
    Text(&'a str),
    Number(Decimal),
    Moment(Moment),
}

#[derive(Debug, Clone, Default)]
enum Cell {
    #[default]
    Unusable,
    Empty,
    Text(Range<usize>),
    Number(Decimal),
    Moment(Moment),
}

#[derive(Debug)]
pub struct Row {
    cells: Vec<Cell>,
    text: String,
}

impl Row {
    pub fn new(columns: usize) -> Self {
        Self {
            cells: vec![Cell::Unusable; columns],
            text: String::new(),
        }
    }

    pub fn clear(&mut self) {
        self.cells.fill(Cell::Unusable);
        self.text.clear();
    }

    pub fn set_empty(&mut self, column: usize) {
        self.cells[column] = Cell::Empty;
    }

    pub fn set(&mut self, column: usize, value: Value<'_>) {
        self.cells[column] = match value {
            Value::Text(text) => {
                let start = self.text.len();
                self.text.push_str(text);
                Cell::Text(start..self.text.len())
            }
            Value::Number(number) => Cell::Number(number),
            Value::Moment(moment) => Cell::Moment(moment),
        };
    }

    pub fn is_usable(&self, column: usize) -> bool {
        !matches!(self.cells[column], Cell::Unusable)
    }

    pub fn is_empty(&self, column: usize) -> bool {
        matches!(self.cells[column], Cell::Empty)
    }

    pub fn value(&self, column: usize) -> Option<Value<'_>> {
        match &self.cells[column] {
            Cell::Unusable | Cell::Empty => None,
            Cell::Text(range) => Some(Value::Text(&self.text[range.clone()])),
            Cell::Number(number) => Some(Value::Number(*number)),
            Cell::Moment(moment) => Some(Value::Moment(*moment)),
        }
    }

    pub fn text(&self, column: usize) -> Option<&str> {
        match self.value(column) {
            Some(Value::Text(text)) => Some(text),
            _ => None,
        }
    }

    pub fn number(&self, column: usize) -> Option<Decimal> {
        match self.value(column) {
            Some(Value::Number(number)) => Some(number),
            _ => None,
        }
    }

    pub fn moment(&self, column: usize) -> Option<Moment> {
        match self.value(column) {
            Some(Value::Moment(moment)) => Some(moment),
            _ => None,
        }
    }
}
