use std::cmp::Ordering;

use crate::contract::{Column, find_column};
use crate::date::Moment;
use crate::number::{Decimal, Overflow};
use crate::row::{Row, ValueType};
use crate::syntax::{
    Comparison, ExpressionError, ExpressionProblem, Node, NodeKind, Operator, parse,
};

#[derive(Debug, Clone)]
pub struct Condition {
    source: String,
    columns: Vec<usize>,
    truth: Truth,
}

type Outcome<T> = Result<Option<T>, Overflow>;

#[derive(Debug, Clone)]
enum Truth {
    Numbers(Numeric, Comparison, Numeric),
    Moments(Temporal, Comparison, Temporal),
    Texts {
        left: Textual,
        right: Textual,
        equal: bool,
    },
    Empty(usize),
    Not(Box<Truth>),
    Both(Box<Truth>, Box<Truth>),
    Either(Box<Truth>, Box<Truth>),
}

#[derive(Debug, Clone)]
enum Numeric {
    Cell(usize),
    Constant(Decimal),
    Negative(Box<Numeric>),
    Absolute(Box<Numeric>),
    Sum(Box<Numeric>, Box<Numeric>),
    Difference(Box<Numeric>, Box<Numeric>),
    Product(Box<Numeric>, Box<Numeric>),
    DaysBetween(Temporal, Temporal),
}

#[derive(Debug, Clone)]
enum Temporal {
    Cell(usize),
    Constant(Moment),
    DateOf(Box<Temporal>),
}

#[derive(Debug, Clone)]
enum Textual {
    Cell(usize),
    Constant(String),
}

enum Typed {
    Truth(Truth),
    Number(Numeric),
    Date(Temporal),
    Datetime(Temporal),
    Text(Textual),
}

impl Condition {
    pub fn compile(source: &str, columns: &[Column]) -> Result<Self, ExpressionError> {
        let node = parse(source)?;
        let mut compiler = Compiler {
            columns,
            used: Vec::new(),
        };
        let truth = compiler.truth(&node, "a condition")?;
        if compiler.used.is_empty() {
            return Err(ExpressionProblem::NoColumn.at(1));
        }
        Ok(Self {
            source: source.trim().to_owned(),
            columns: compiler.used,
            truth,
        })
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn columns(&self) -> &[usize] {
        &self.columns
    }

    pub fn holds(&self, row: &Row) -> Outcome<bool> {
        self.truth.holds(row)
    }
}

struct Compiler<'a> {
    columns: &'a [Column],
    used: Vec<usize>,
}

impl Compiler<'_> {
    fn typed(&mut self, node: &Node) -> Result<Typed, ExpressionError> {
        Ok(match &node.kind {
            NodeKind::Column(name) => {
                let index = self.column(name, node.at)?;
                match self.columns[index].value_type() {
                    ValueType::Text => Typed::Text(Textual::Cell(index)),
                    ValueType::Number => Typed::Number(Numeric::Cell(index)),
                    ValueType::Date => Typed::Date(Temporal::Cell(index)),
                    ValueType::Datetime => Typed::Datetime(Temporal::Cell(index)),
                }
            }
            NodeKind::Text(text) => Typed::Text(Textual::Constant(text.clone())),
            NodeKind::Number(number) => Typed::Number(Numeric::Constant(*number)),
            NodeKind::Date(date) => Typed::Date(Temporal::Constant(*date)),
            NodeKind::Datetime(moment) => Typed::Datetime(Temporal::Constant(*moment)),
            NodeKind::Call { function, argument } => self.call(function, argument, node.at)?,
            NodeKind::Not(inner) => Typed::Truth(Truth::Not(Box::new(self.truth(inner, "`not`")?))),
            NodeKind::Negative(inner) => {
                Typed::Number(Numeric::Negative(Box::new(self.number(inner, "`-`")?)))
            }
            NodeKind::IsEmpty { operand, negated } => {
                Typed::Truth(self.is_empty(operand, *negated)?)
            }
            NodeKind::Binary {
                operator,
                left,
                right,
            } => self.binary(*operator, left, right, node.at)?,
        })
    }

    fn column(&mut self, name: &str, at: usize) -> Result<usize, ExpressionError> {
        let index = find_column(self.columns, name)
            .map_err(|unknown| ExpressionProblem::UnknownColumn(unknown).at(at))?;
        if !self.used.contains(&index) {
            self.used.push(index);
        }
        Ok(index)
    }

    fn call(
        &mut self,
        function: &str,
        argument: &Node,
        at: usize,
    ) -> Result<Typed, ExpressionError> {
        match function {
            "abs" => {
                let number = self.number(argument, "`abs`")?;
                Ok(Typed::Number(Numeric::Absolute(Box::new(number))))
            }
            "date" => match self.typed(argument)? {
                Typed::Datetime(moment) => Ok(Typed::Date(Temporal::DateOf(Box::new(moment)))),
                other => Err(wrong_type("`date`", "a date and time", &other, argument.at)),
            },
            _ => Err(ExpressionProblem::UnknownFunction(function.to_owned()).at(at)),
        }
    }

    fn is_empty(&mut self, operand: &Node, negated: bool) -> Result<Truth, ExpressionError> {
        let NodeKind::Column(name) = &operand.kind else {
            return Err(ExpressionProblem::EmptyNeedsColumn.at(operand.at));
        };
        let empty = Truth::Empty(self.column(name, operand.at)?);
        Ok(if negated {
            Truth::Not(Box::new(empty))
        } else {
            empty
        })
    }

    fn binary(
        &mut self,
        operator: Operator,
        left: &Node,
        right: &Node,
        at: usize,
    ) -> Result<Typed, ExpressionError> {
        Ok(match operator {
            Operator::And => Typed::Truth(Truth::Both(
                Box::new(self.truth(left, "`and`")?),
                Box::new(self.truth(right, "`and`")?),
            )),
            Operator::Or => Typed::Truth(Truth::Either(
                Box::new(self.truth(left, "`or`")?),
                Box::new(self.truth(right, "`or`")?),
            )),
            Operator::Compare(comparison) => {
                Typed::Truth(self.compare(comparison, left, right, at)?)
            }
            Operator::Plus => Typed::Number(Numeric::Sum(
                Box::new(self.number(left, "`+`")?),
                Box::new(self.number(right, "`+`")?),
            )),
            Operator::Times => Typed::Number(Numeric::Product(
                Box::new(self.number(left, "`*`")?),
                Box::new(self.number(right, "`*`")?),
            )),
            Operator::Minus => Typed::Number(self.subtract(left, right)?),
        })
    }

    fn subtract(&mut self, left: &Node, right: &Node) -> Result<Numeric, ExpressionError> {
        match self.typed(left)? {
            Typed::Date(later) => match self.typed(right)? {
                Typed::Date(earlier) => Ok(Numeric::DaysBetween(later, earlier)),
                other => Err(wrong_type("a date minus", "a date", &other, right.at)),
            },
            Typed::Number(from) => Ok(Numeric::Difference(
                Box::new(from),
                Box::new(self.number(right, "`-`")?),
            )),
            other => Err(wrong_type("`-`", "numbers or dates", &other, left.at)),
        }
    }

    fn compare(
        &mut self,
        comparison: Comparison,
        left: &Node,
        right: &Node,
        at: usize,
    ) -> Result<Truth, ExpressionError> {
        let left = (self.typed(left)?, left.at);
        let right = (self.typed(right)?, right.at);
        Ok(match (left.0, right.0) {
            (Typed::Number(left), Typed::Number(right)) => Truth::Numbers(left, comparison, right),
            (Typed::Date(left), Typed::Date(right))
            | (Typed::Datetime(left), Typed::Datetime(right)) => {
                Truth::Moments(left, comparison, right)
            }
            (Typed::Text(left), Typed::Text(right)) => match comparison {
                Comparison::Equal | Comparison::Different => Truth::Texts {
                    left,
                    right,
                    equal: comparison == Comparison::Equal,
                },
                _ => return Err(ExpressionProblem::TextHasNoOrder.at(at)),
            },
            (first, second) => {
                let (found, position) = match (first.value_type(), second.value_type()) {
                    (Some(first), Some(second)) => {
                        return Err(ExpressionProblem::Incomparable {
                            operator: comparison,
                            left: first,
                            right: second,
                        }
                        .at(at));
                    }
                    (None, _) => (first, left.1),
                    (_, None) => (second, right.1),
                };
                return Err(wrong_type("a comparison", "values", &found, position));
            }
        })
    }

    fn truth(&mut self, node: &Node, place: &'static str) -> Result<Truth, ExpressionError> {
        match self.typed(node)? {
            Typed::Truth(truth) => Ok(truth),
            other => Err(wrong_type(place, "a comparison", &other, node.at)),
        }
    }

    fn number(&mut self, node: &Node, place: &'static str) -> Result<Numeric, ExpressionError> {
        match self.typed(node)? {
            Typed::Number(number) => Ok(number),
            other => Err(wrong_type(place, "numbers", &other, node.at)),
        }
    }
}

impl Typed {
    fn value_type(&self) -> Option<ValueType> {
        match self {
            Self::Truth(_) => None,
            Self::Number(_) => Some(ValueType::Number),
            Self::Date(_) => Some(ValueType::Date),
            Self::Datetime(_) => Some(ValueType::Datetime),
            Self::Text(_) => Some(ValueType::Text),
        }
    }
}

fn wrong_type(
    place: &'static str,
    expected: &'static str,
    found: &Typed,
    at: usize,
) -> ExpressionError {
    ExpressionProblem::WrongType {
        place,
        expected,
        found: match found.value_type() {
            Some(value_type) => value_type.name(),
            None => "a condition",
        },
    }
    .at(at)
}

impl Truth {
    fn holds(&self, row: &Row) -> Outcome<bool> {
        Ok(match self {
            Self::Numbers(left, comparison, right) => {
                compare(left.value(row)?, *comparison, right.value(row)?)
            }
            Self::Moments(left, comparison, right) => {
                compare(left.value(row), *comparison, right.value(row))
            }
            Self::Texts { left, right, equal } => left
                .value(row)
                .zip(right.value(row))
                .map(|(left, right)| (left == right) == *equal),
            Self::Empty(column) => Some(row.is_empty(*column)),
            Self::Not(inner) => inner.holds(row)?.map(|holds| !holds),
            Self::Both(left, right) => match left.holds(row)? {
                Some(false) => Some(false),
                left => match (left, right.holds(row)?) {
                    (_, Some(false)) => Some(false),
                    (Some(true), Some(true)) => Some(true),
                    _ => None,
                },
            },
            Self::Either(left, right) => match left.holds(row)? {
                Some(true) => Some(true),
                left => match (left, right.holds(row)?) {
                    (_, Some(true)) => Some(true),
                    (Some(false), Some(false)) => Some(false),
                    _ => None,
                },
            },
        })
    }
}

fn compare<T: Ord>(left: Option<T>, comparison: Comparison, right: Option<T>) -> Option<bool> {
    let ordering = left?.cmp(&right?);
    Some(match comparison {
        Comparison::Equal => ordering == Ordering::Equal,
        Comparison::Different => ordering != Ordering::Equal,
        Comparison::Less => ordering == Ordering::Less,
        Comparison::AtMost => ordering != Ordering::Greater,
        Comparison::Greater => ordering == Ordering::Greater,
        Comparison::AtLeast => ordering != Ordering::Less,
    })
}

impl Numeric {
    fn value(&self, row: &Row) -> Outcome<Decimal> {
        Ok(match self {
            Self::Cell(column) => row.number(*column),
            Self::Constant(number) => Some(*number),
            Self::Negative(inner) => inner.value(row)?.map(Decimal::negated),
            Self::Absolute(inner) => inner.value(row)?.map(Decimal::absolute),
            Self::Sum(left, right) => combine(left, right, row, Decimal::plus)?,
            Self::Difference(left, right) => {
                combine(left, right, row, |left, right| left.plus(right.negated()))?
            }
            Self::Product(left, right) => combine(left, right, row, Decimal::times)?,
            Self::DaysBetween(later, earlier) => later
                .value(row)
                .zip(earlier.value(row))
                .map(|(later, earlier)| Decimal::from(later.day_number() - earlier.day_number())),
        })
    }
}

fn combine(
    left: &Numeric,
    right: &Numeric,
    row: &Row,
    operation: fn(Decimal, Decimal) -> Result<Decimal, Overflow>,
) -> Outcome<Decimal> {
    match left.value(row)?.zip(right.value(row)?) {
        Some((left, right)) => operation(left, right).map(Some),
        None => Ok(None),
    }
}

impl Temporal {
    fn value(&self, row: &Row) -> Option<Moment> {
        match self {
            Self::Cell(column) => row.moment(*column),
            Self::Constant(moment) => Some(*moment),
            Self::DateOf(inner) => inner.value(row).map(Moment::date),
        }
    }
}

impl Textual {
    fn value<'a>(&'a self, row: &'a Row) -> Option<&'a str> {
        match self {
            Self::Cell(column) => row.text(*column),
            Self::Constant(text) => Some(text),
        }
    }
}

#[cfg(test)]
mod tests;
