use crate::contract::{Column, Kind, TextRules};
use crate::date::DateError;
use crate::encoding::DecodeError;
use crate::number::{NumberError, NumberFormat};
use crate::report::Rule;
use crate::row::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Violation {
    Missing,
    Undecodable(DecodeError),
    NotANumber(NumberError),
    NotADate(DateError),
    OutOfRange,
    TooManyDecimals(u32),
    WrongLength(usize),
    PatternMismatch,
    NotAllowed,
}

impl Violation {
    pub fn rule(self) -> Rule {
        match self {
            Self::Missing => Rule::Required,
            Self::Undecodable(_) => Rule::Encoding,
            Self::NotANumber(_) | Self::NotADate(_) => Rule::Type,
            Self::OutOfRange => Rule::Range,
            Self::TooManyDecimals(_) => Rule::Decimals,
            Self::WrongLength(_) => Rule::Length,
            Self::PatternMismatch => Rule::Pattern,
            Self::NotAllowed => Rule::OneOf,
        }
    }

    pub fn note(self) -> Option<String> {
        match self {
            Self::Undecodable(error) => Some(error.to_string()),
            Self::NotANumber(error) => Some(error.to_string()),
            Self::NotADate(DateError::Layout) => None,
            Self::NotADate(error) => Some(error.to_string()),
            Self::TooManyDecimals(found) => Some(format!("{found} decimals")),
            Self::WrongLength(1) => Some("1 character".to_owned()),
            Self::WrongLength(found) => Some(format!("{found} characters")),
            Self::Missing | Self::OutOfRange | Self::PatternMismatch | Self::NotAllowed => None,
        }
    }
}

impl Column {
    pub fn check<'a>(
        &self,
        text: &'a str,
        numbers: &NumberFormat,
        mut found: impl FnMut(Violation),
    ) -> Option<Value<'a>> {
        match &self.kind {
            Kind::Text(rules) => {
                rules.check(text, found);
                Some(Value::Text(text))
            }
            Kind::Integer(bounds) => match numbers.parse_integer(text) {
                Err(error) => {
                    found(Violation::NotANumber(error));
                    None
                }
                Ok(number) => {
                    if !bounds.contains(&number) {
                        found(Violation::OutOfRange);
                    }
                    Some(Value::Number(number))
                }
            },
            Kind::Decimal {
                bounds,
                max_decimals,
            } => match numbers.parse(text) {
                Err(error) => {
                    found(Violation::NotANumber(error));
                    None
                }
                Ok(number) => {
                    if max_decimals.is_some_and(|limit| number.scale() > limit) {
                        found(Violation::TooManyDecimals(number.scale()));
                    }
                    if !bounds.contains(&number) {
                        found(Violation::OutOfRange);
                    }
                    Some(Value::Number(number))
                }
            },
            Kind::Date { pattern, bounds } => match pattern.read(text) {
                Err(error) => {
                    found(Violation::NotADate(error));
                    None
                }
                Ok(moment) => {
                    if !bounds.contains(&moment) {
                        found(Violation::OutOfRange);
                    }
                    Some(Value::Moment(moment))
                }
            },
        }
    }

    pub fn expectation(&self, rule: Rule) -> String {
        match (rule, &self.kind) {
            (Rule::Required, _) => "empty, but required".to_owned(),
            (Rule::Encoding, _) => "cannot be decoded".to_owned(),
            (Rule::Type, Kind::Integer(_)) => "not a whole number".to_owned(),
            (Rule::Type, Kind::Decimal { .. }) => "not a decimal number".to_owned(),
            (Rule::Type, Kind::Date { pattern, .. }) => format!("not a date in {pattern}"),
            (Rule::Range, Kind::Integer(bounds) | Kind::Decimal { bounds, .. }) => {
                format!("out of range, expected {bounds}")
            }
            (Rule::Range, Kind::Date { bounds, .. }) => format!("out of range, expected {bounds}"),
            (
                Rule::Decimals,
                Kind::Decimal {
                    max_decimals: Some(limit),
                    ..
                },
            ) => format!("too many decimals, expected at most {limit}"),
            (Rule::Length, Kind::Text(rules)) => {
                format!("wrong length, expected {} characters", rules.length)
            }
            (
                Rule::Pattern,
                Kind::Text(TextRules {
                    pattern: Some(pattern),
                    ..
                }),
            ) => {
                format!("does not match {}", pattern.source)
            }
            (
                Rule::OneOf,
                Kind::Text(TextRules {
                    one_of: Some(allowed),
                    ..
                }),
            ) => {
                format!("not one of {}", allowed.join(", "))
            }
            (rule, _) => rule.name().to_owned(),
        }
    }
}

impl TextRules {
    fn check(&self, text: &str, mut found: impl FnMut(Violation)) {
        if self.length.min.is_some() || self.length.max.is_some() {
            let length = text.chars().count();
            if !self.length.contains(&length) {
                found(Violation::WrongLength(length));
            }
        }
        if let Some(pattern) = &self.pattern
            && !pattern.regex.is_match(text)
        {
            found(Violation::PatternMismatch);
        }
        if let Some(allowed) = &self.one_of
            && !allowed.iter().any(|option| option == text)
        {
            found(Violation::NotAllowed);
        }
    }
}
