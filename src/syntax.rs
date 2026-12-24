use std::fmt;

use crate::contract::UnknownColumn;
use crate::date::{DateError, Moment};
use crate::number::{Decimal, NumberError, NumberFormat};
use crate::row::ValueType;

const MAX_TOKENS: usize = 256;
const DATE_LENGTH: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{problem} (character {at})")]
pub struct ExpressionError {
    pub at: usize,
    pub problem: ExpressionProblem,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ExpressionProblem {
    #[error("more than {MAX_TOKENS} words and symbols, split it into several rules")]
    TooLong,
    #[error("unexpected {0:?}")]
    UnexpectedCharacter(char),
    #[error("the {0} opened here is never closed")]
    Unclosed(char),
    #[error("not a number, {0}")]
    Number(NumberError),
    #[error("not a date, {0}")]
    Date(DateError),
    #[error("expected {expected}, found {found}")]
    Unexpected { expected: Expected, found: String },
    #[error("comparisons cannot be chained, join them with `and`")]
    ChainedComparison,
    #[error(transparent)]
    UnknownColumn(UnknownColumn),
    #[error("there is no function `{0}`, only `abs` and `date`")]
    UnknownFunction(String),
    #[error("`{operator}` cannot compare {left} with {right}")]
    Incomparable {
        operator: Comparison,
        left: ValueType,
        right: ValueType,
    },
    #[error("text can only be compared with `=` and `!=`")]
    TextHasNoOrder,
    #[error("{place} needs {expected}, this is {found}")]
    WrongType {
        place: &'static str,
        expected: &'static str,
        found: &'static str,
    },
    #[error("`is empty` applies to a column")]
    EmptyNeedsColumn,
    #[error("the condition does not mention any column")]
    NoColumn,
}

impl ExpressionProblem {
    pub fn at(self, at: usize) -> ExpressionError {
        ExpressionError { at, problem: self }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Expected {
    #[error("a column or a value")]
    Operand,
    #[error("an operator")]
    Operator,
    #[error("`)`")]
    ClosingParenthesis,
    #[error("`empty`")]
    Empty,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comparison {
    Equal,
    Different,
    Less,
    AtMost,
    Greater,
    AtLeast,
}

impl fmt::Display for Comparison {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Equal => "=",
            Self::Different => "!=",
            Self::Less => "<",
            Self::AtMost => "<=",
            Self::Greater => ">",
            Self::AtLeast => ">=",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Or,
    And,
    Compare(Comparison),
    Plus,
    Minus,
    Times,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub at: usize,
    pub kind: NodeKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum NodeKind {
    Column(String),
    Text(String),
    Number(Decimal),
    Date(Moment),
    Datetime(Moment),
    Call {
        function: String,
        argument: Box<Node>,
    },
    Not(Box<Node>),
    Negative(Box<Node>),
    IsEmpty {
        operand: Box<Node>,
        negated: bool,
    },
    Binary {
        operator: Operator,
        left: Box<Node>,
        right: Box<Node>,
    },
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Word(String),
    Column(String),
    Text(String),
    Number(Decimal),
    Date(Moment),
    Datetime(Moment),
    Operator(Operator),
    Open,
    Close,
    Not,
    Is,
    Empty,
    End,
}

#[derive(Debug)]
struct Placed {
    at: usize,
    source: String,
    token: Token,
}

fn tokenize(source: &str) -> Result<Vec<Placed>, ExpressionError> {
    let mut tokens = Vec::new();
    let mut rest = source;
    let mut at = 1;
    loop {
        let trimmed = rest.trim_start();
        at += rest.chars().count() - trimmed.chars().count();
        rest = trimmed;
        if rest.is_empty() {
            break;
        }
        if tokens.len() == MAX_TOKENS {
            return Err(ExpressionProblem::TooLong.at(at));
        }
        let (token, length) = next_token(rest).map_err(|problem| problem.at(at))?;
        let (source, tail) = rest.split_at(length);
        tokens.push(Placed {
            at,
            source: source.to_owned(),
            token,
        });
        at += source.chars().count();
        rest = tail;
    }
    tokens.push(Placed {
        at,
        source: String::new(),
        token: Token::End,
    });
    Ok(tokens)
}

fn next_token(rest: &str) -> Result<(Token, usize), ExpressionProblem> {
    let symbols = [
        (
            "!=",
            Token::Operator(Operator::Compare(Comparison::Different)),
        ),
        ("<=", Token::Operator(Operator::Compare(Comparison::AtMost))),
        (
            ">=",
            Token::Operator(Operator::Compare(Comparison::AtLeast)),
        ),
        ("<", Token::Operator(Operator::Compare(Comparison::Less))),
        (">", Token::Operator(Operator::Compare(Comparison::Greater))),
        ("=", Token::Operator(Operator::Compare(Comparison::Equal))),
        ("+", Token::Operator(Operator::Plus)),
        ("-", Token::Operator(Operator::Minus)),
        ("*", Token::Operator(Operator::Times)),
        ("(", Token::Open),
        (")", Token::Close),
    ];
    for (symbol, token) in symbols {
        if rest.starts_with(symbol) {
            return Ok((token, symbol.len()));
        }
    }
    let first = rest.chars().next().unwrap_or_default();
    match first {
        '\'' | '"' | '`' => {
            let body = &rest[1..];
            let length = body.find(first).ok_or(ExpressionProblem::Unclosed(first))?;
            let content = body[..length].to_owned();
            let token = if first == '`' {
                Token::Column(content)
            } else {
                Token::Text(content)
            };
            Ok((token, length + 2))
        }
        '0'..='9' => read_literal(rest),
        _ if is_word(first) => {
            let length = rest.find(|next| !is_word(next)).unwrap_or(rest.len());
            Ok((read_word(&rest[..length]), length))
        }
        other => Err(ExpressionProblem::UnexpectedCharacter(other)),
    }
}

fn is_word(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_'
}

fn read_word(word: &str) -> Token {
    match word {
        "and" => Token::Operator(Operator::And),
        "or" => Token::Operator(Operator::Or),
        "not" => Token::Not,
        "is" => Token::Is,
        "empty" => Token::Empty,
        _ => Token::Word(word.to_owned()),
    }
}

fn read_literal(rest: &str) -> Result<(Token, usize), ExpressionProblem> {
    if looks_like_a_date(rest) {
        let with_time = rest[DATE_LENGTH..].starts_with('T');
        let length = rest
            .find(|next| !(is_word(next) || matches!(next, '-' | ':')))
            .unwrap_or(rest.len());
        let text = &rest[..length];
        let token = if with_time {
            Moment::iso_datetime(text).map(Token::Datetime)
        } else {
            Moment::iso_date(text).map(Token::Date)
        };
        return Ok((token.map_err(ExpressionProblem::Date)?, length));
    }
    let length = rest
        .find(|next| !(is_word(next) || matches!(next, '.' | ',')))
        .unwrap_or(rest.len());
    let number = NumberFormat::PLAIN
        .parse(&rest[..length])
        .map_err(ExpressionProblem::Number)?;
    Ok((Token::Number(number), length))
}

fn looks_like_a_date(text: &str) -> bool {
    text.len() >= DATE_LENGTH
        && text
            .bytes()
            .take(DATE_LENGTH)
            .enumerate()
            .all(|(index, byte)| match index {
                4 | 7 => byte == b'-',
                _ => byte.is_ascii_digit(),
            })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Strength {
    Or,
    And,
    Not,
    Compare,
    Add,
    Multiply,
    Negate,
}

impl Operator {
    fn strengths(self) -> (Strength, Strength) {
        match self {
            Self::Or => (Strength::Or, Strength::And),
            Self::And => (Strength::And, Strength::Not),
            Self::Compare(_) => (Strength::Compare, Strength::Add),
            Self::Plus | Self::Minus => (Strength::Add, Strength::Multiply),
            Self::Times => (Strength::Multiply, Strength::Negate),
        }
    }
}

pub fn parse(source: &str) -> Result<Node, ExpressionError> {
    let mut parser = Parser {
        tokens: tokenize(source)?,
        next: 0,
    };
    let node = parser.expression(Strength::Or)?;
    match parser.peek() {
        Token::End => Ok(node),
        _ => Err(parser.unexpected(Expected::Operator)),
    }
}

struct Parser {
    tokens: Vec<Placed>,
    next: usize,
}

impl Parser {
    fn current(&self) -> &Placed {
        &self.tokens[self.next]
    }

    fn peek(&self) -> &Token {
        &self.current().token
    }

    fn at(&self) -> usize {
        self.current().at
    }

    fn advance(&mut self) {
        self.next = (self.next + 1).min(self.tokens.len() - 1);
    }

    fn accept(&mut self, token: &Token) -> bool {
        let found = self.peek() == token;
        if found {
            self.advance();
        }
        found
    }

    fn unexpected(&self, expected: Expected) -> ExpressionError {
        let Placed { at, source, token } = self.current();
        let found = match token {
            Token::End => "the end".to_owned(),
            _ => format!("`{source}`"),
        };
        ExpressionProblem::Unexpected { expected, found }.at(*at)
    }

    fn expression(&mut self, weakest: Strength) -> Result<Node, ExpressionError> {
        let mut left = self.operand()?;
        let mut compared = false;
        loop {
            let at = self.at();
            let (operator, strength) = match self.peek() {
                Token::Is => (None, Strength::Compare),
                Token::Operator(operator) => (Some(*operator), operator.strengths().0),
                _ => return Ok(left),
            };
            if strength < weakest {
                return Ok(left);
            }
            if strength == Strength::Compare && std::mem::replace(&mut compared, true) {
                return Err(ExpressionProblem::ChainedComparison.at(at));
            }
            self.advance();
            let kind = match operator {
                None => self.is_empty(left)?,
                Some(operator) => NodeKind::Binary {
                    operator,
                    left: Box::new(left),
                    right: Box::new(self.expression(operator.strengths().1)?),
                },
            };
            left = Node { at, kind };
        }
    }

    fn is_empty(&mut self, operand: Node) -> Result<NodeKind, ExpressionError> {
        let negated = self.accept(&Token::Not);
        if !self.accept(&Token::Empty) {
            return Err(self.unexpected(Expected::Empty));
        }
        Ok(NodeKind::IsEmpty {
            operand: Box::new(operand),
            negated,
        })
    }

    fn operand(&mut self) -> Result<Node, ExpressionError> {
        let at = self.at();
        let kind = match self.peek().clone() {
            Token::Text(text) => NodeKind::Text(text),
            Token::Number(number) => NodeKind::Number(number),
            Token::Date(date) => NodeKind::Date(date),
            Token::Datetime(datetime) => NodeKind::Datetime(datetime),
            Token::Column(name) => NodeKind::Column(name),
            Token::Word(word) => {
                self.advance();
                let kind = if self.accept(&Token::Open) {
                    NodeKind::Call {
                        function: word,
                        argument: Box::new(self.parenthesized()?),
                    }
                } else {
                    NodeKind::Column(word)
                };
                return Ok(Node { at, kind });
            }
            Token::Open => {
                self.advance();
                return self.parenthesized();
            }
            Token::Not => {
                self.advance();
                let kind = NodeKind::Not(Box::new(self.expression(Strength::Not)?));
                return Ok(Node { at, kind });
            }
            Token::Operator(Operator::Minus) => {
                self.advance();
                let kind = NodeKind::Negative(Box::new(self.expression(Strength::Negate)?));
                return Ok(Node { at, kind });
            }
            Token::Operator(_) | Token::Close | Token::Is | Token::Empty | Token::End => {
                return Err(self.unexpected(Expected::Operand));
            }
        };
        self.advance();
        Ok(Node { at, kind })
    }

    fn parenthesized(&mut self) -> Result<Node, ExpressionError> {
        let node = self.expression(Strength::Or)?;
        if !self.accept(&Token::Close) {
            return Err(self.unexpected(Expected::ClosingParenthesis));
        }
        Ok(node)
    }
}
