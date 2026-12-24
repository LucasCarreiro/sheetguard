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
                match self.columns[index].value_type {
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
mod tests {
    use super::*;
    use crate::contract::Contract;
    use crate::number::NumberFormat;
    use crate::row::Value;

    const COLUMNS: [(&str, &str); 7] = [
        ("price", "type = \"decimal\""),
        ("units", "type = \"integer\""),
        ("status", "type = \"text\""),
        ("unit cost", "type = \"decimal\""),
        ("sold", "type = \"date\"\nformat = \"YYYY-MM-DD\""),
        ("due", "type = \"date\"\nformat = \"YYYY-MM-DD\""),
        (
            "packed",
            "type = \"datetime\"\nformat = \"YYYY-MM-DDThh:mm:ss\"",
        ),
    ];

    fn columns() -> Vec<Column> {
        let source: String = COLUMNS
            .iter()
            .map(|(name, options)| format!("[[column]]\nname = \"{name}\"\n{options}\n"))
            .collect();
        Contract::parse(&source).unwrap().columns
    }

    fn row(cells: [&str; 7]) -> Row {
        let columns = columns();
        let mut row = Row::new(columns.len());
        for (index, (column, text)) in columns.iter().zip(cells).enumerate() {
            if text.is_empty() {
                row.set_empty(index);
            } else {
                let value = column
                    .check(text, &NumberFormat::PLAIN, |violation| {
                        panic!("{violation:?}")
                    })
                    .unwrap();
                row.set(index, value);
            }
        }
        row
    }

    fn full_row() -> Row {
        row([
            "2.50",
            "4",
            "sent",
            "-1.5",
            "2026-02-27",
            "2026-03-02",
            "2026-02-27T18:30:00",
        ])
    }

    fn holds(source: &str, row: &Row) -> Option<bool> {
        Condition::compile(source, &columns())
            .unwrap_or_else(|error| panic!("{source}: {error}"))
            .holds(row)
            .unwrap()
    }

    fn problem(source: &str) -> String {
        match Condition::compile(source, &columns()) {
            Ok(_) => panic!("{source} was accepted"),
            Err(error) => error.to_string(),
        }
    }

    #[test]
    fn evaluates_arithmetic_and_comparisons() {
        let row = full_row();
        for (source, expected) in [
            ("price * units = 10", true),
            ("price * units = 10.01", false),
            ("price + units * 2 = 10.5", true),
            ("(price + units) * 2 = 13", true),
            ("units - 1 - 1 = 2", true),
            ("units - (1 - 1) = 4", true),
            ("-units + 5 = 1", true),
            ("units * -2 = -8", true),
            ("- -units = 4", true),
            ("abs(`unit cost`) = 1.5", true),
            ("abs(price - 2.51) <= 0.01", true),
            ("abs(price - 2.511) <= 0.01", false),
            ("units != 4", false),
            ("units < 4", false),
            ("units <= 4", true),
            ("units > 4", false),
            ("units >= 4", true),
            ("status = \"sent\"", true),
            ("status = 'Sent'", false),
            ("status != 'open'", true),
        ] {
            assert_eq!(holds(source, &row), Some(expected), "{source}");
        }
    }

    #[test]
    fn evaluates_dates() {
        let row = full_row();
        for (source, expected) in [
            ("due > sold", true),
            ("due - sold = 3", true),
            ("sold - due = -3", true),
            ("sold = 2026-02-27", true),
            ("sold < 2026-02-27", false),
            ("date(packed) = sold", true),
            ("packed > 2026-02-27T18:29:59", true),
            ("date(packed) - sold = 0", true),
            ("due - 2026-01-01 = 60", true),
        ] {
            assert_eq!(holds(source, &row), Some(expected), "{source}");
        }
    }

    #[test]
    fn binds_not_tighter_than_and_and_tighter_than_or() {
        let row = full_row();
        for (source, expected) in [
            ("units = 4 or units = 5 and units = 6", true),
            ("(units = 4 or units = 5) and units = 6", false),
            ("not units = 5 and units = 4", true),
            ("not (units = 5 or units = 4)", false),
            ("not units = 4 or units = 4", true),
            ("not not units = 4", true),
        ] {
            assert_eq!(holds(source, &row), Some(expected), "{source}");
        }
    }

    #[test]
    fn follows_three_valued_logic_when_a_cell_is_empty() {
        let row = row(["", "4", "", "1", "2026-02-27", "", ""]);
        let truths = [
            ("units = 4", Some(true)),
            ("units = 5", Some(false)),
            ("price = 1", None),
        ];
        for (left, a) in truths {
            assert_eq!(holds(&format!("not {left}"), &row), a.map(|a| !a));
            for (right, b) in truths {
                let both = match (a, b) {
                    (Some(false), _) | (_, Some(false)) => Some(false),
                    (Some(true), Some(true)) => Some(true),
                    _ => None,
                };
                let either = match (a, b) {
                    (Some(true), _) | (_, Some(true)) => Some(true),
                    (Some(false), Some(false)) => Some(false),
                    _ => None,
                };
                assert_eq!(holds(&format!("{left} and {right}"), &row), both);
                assert_eq!(holds(&format!("{left} or {right}"), &row), either);
            }
        }
        for source in [
            "price * units > 0",
            "abs(-price) > 0",
            "due >= sold",
            "due - sold > 0",
            "date(packed) = sold",
            "status != 'x'",
        ] {
            assert_eq!(holds(source, &row), None, "{source}");
        }
        assert_eq!(holds("price is empty", &row), Some(true));
        assert_eq!(holds("price is not empty", &row), Some(false));
        assert_eq!(holds("units is empty or price > 1", &row), None);
    }

    #[test]
    fn reports_results_that_do_not_fit_instead_of_guessing() {
        let row = row([&"9".repeat(38), "4", "x", "1", "", "", ""]);
        let condition = |source| Condition::compile(source, &columns()).unwrap();
        assert!(condition("price * units > 0").holds(&row).is_err());
        assert!(condition("price + 1 > 0").holds(&row).is_err());
        assert_eq!(
            condition("units = 5 and price * units > 0").holds(&row),
            Ok(Some(false))
        );
    }

    #[test]
    fn lists_each_column_once_in_order_of_appearance() {
        let condition = Condition::compile("due >= sold and due - sold < units", &columns());
        assert_eq!(condition.unwrap().columns(), [5, 4, 1]);
    }

    #[test]
    fn explains_what_is_wrong_and_where() {
        for (source, expected) in [
            (
                "",
                "expected a column or a value, found the end (character 1)",
            ),
            (
                "units >",
                "expected a column or a value, found the end (character 8)",
            ),
            (
                "units = 1 2",
                "expected an operator, found `2` (character 11)",
            ),
            (
                "units AND price",
                "expected an operator, found `AND` (character 7)",
            ),
            ("(units = 1", "expected `)`, found the end (character 11)"),
            (
                "units == 1",
                "expected a column or a value, found `=` (character 8)",
            ),
            (
                "price is null",
                "expected `empty`, found `null` (character 10)",
            ),
            ("price / 2 = 1", "unexpected '/' (character 7)"),
            (
                "status = 'x",
                "the ' opened here is never closed (character 10)",
            ),
            (
                "1 < units < 5",
                "comparisons cannot be chained, join them with `and` (character 11)",
            ),
            (
                "prise > 1",
                "there is no column `prise`, did you mean `price`? (character 1)",
            ),
            ("weight > 1", "there is no column `weight` (character 1)"),
            (
                "round(price) = 1",
                "there is no function `round`, only `abs` and `date` (character 1)",
            ),
            (
                "price = 1,5",
                "not a number, `,` is not the decimal separator, `.` is (character 9)",
            ),
            (
                "sold > 2026-02-30",
                "not a date, day 30 does not exist in month 2 of 2026 (character 8)",
            ),
            (
                "status = 1",
                "`=` cannot compare text with a number (character 8)",
            ),
            (
                "packed >= sold",
                "`>=` cannot compare a date and time with a date (character 8)",
            ),
            (
                "status > 'a'",
                "text can only be compared with `=` and `!=` (character 8)",
            ),
            (
                "sold + 1 > due",
                "`+` needs numbers, this is a date (character 1)",
            ),
            (
                "due - 1 > sold",
                "a date minus needs a date, this is a number (character 7)",
            ),
            (
                "packed - packed > 1",
                "`-` needs numbers or dates, this is a date and time (character 1)",
            ),
            (
                "date(sold) = due",
                "`date` needs a date and time, this is a date (character 6)",
            ),
            (
                "price",
                "a condition needs a comparison, this is a number (character 1)",
            ),
            (
                "price = (units = 1)",
                "a comparison needs values, this is a condition (character 16)",
            ),
            (
                "price + 1 is empty",
                "`is empty` applies to a column (character 7)",
            ),
            (
                "1 = 1",
                "the condition does not mention any column (character 1)",
            ),
            (
                "\u{e7} = 'x",
                "the ' opened here is never closed (character 5)",
            ),
        ] {
            assert_eq!(problem(source), expected, "{source}");
        }
    }

    #[test]
    fn limits_the_size_of_a_condition() {
        let nested = format!("{}units{} = 1", "(".repeat(100), ")".repeat(100));
        assert_eq!(holds(&nested, &full_row()), Some(false));
        for source in [
            "(".repeat(100_000),
            format!("units{} = 1", " + 1".repeat(500)),
        ] {
            assert!(problem(&source).starts_with("more than 256 words and symbols"));
        }
    }

    #[test]
    fn keeps_typed_values_apart_in_a_row() {
        let row = full_row();
        assert_eq!(row.value(2), Some(Value::Text("sent")));
        assert_eq!(row.number(2), None);
        assert_eq!(row.text(0), None);
    }
}
