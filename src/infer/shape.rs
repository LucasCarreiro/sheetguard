const MAX_LENGTH: usize = 40;
const SPECIAL_IN_PATTERNS: &str = r"\.+*?()|[]{}^$";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Position {
    Always(char),
    Class(Class),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Class {
    digit: bool,
    upper: bool,
    lower: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shape(Vec<Position>);

impl Class {
    fn of(letter: char) -> Option<Self> {
        letter.is_ascii_alphanumeric().then_some(Self {
            digit: letter.is_ascii_digit(),
            upper: letter.is_ascii_uppercase(),
            lower: letter.is_ascii_lowercase(),
        })
    }

    fn join(self, other: Self) -> Self {
        Self {
            digit: self.digit || other.digit,
            upper: self.upper || other.upper,
            lower: self.lower || other.lower,
        }
    }

    fn pattern(self) -> String {
        if !self.upper && !self.lower {
            return r"\d".to_owned();
        }
        let ranges = [
            (self.digit, "0-9"),
            (self.upper, "A-Z"),
            (self.lower, "a-z"),
        ];
        let used: String = ranges
            .into_iter()
            .filter_map(|(used, range)| used.then_some(range))
            .collect();
        format!("[{used}]")
    }
}

impl Position {
    fn of(letter: char) -> Self {
        match Class::of(letter) {
            Some(class) if class.digit => Self::Class(class),
            _ => Self::Always(letter),
        }
    }

    fn widen(self, letter: char) -> Option<Self> {
        let class = match self {
            Self::Always(expected) if expected == letter => return Some(self),
            Self::Always(expected) => Class::of(expected)?,
            Self::Class(class) => class,
        };
        Some(Self::Class(class.join(Class::of(letter)?)))
    }

    fn pattern(self) -> String {
        match self {
            Self::Always(letter) if SPECIAL_IN_PATTERNS.contains(letter) => format!("\\{letter}"),
            Self::Always(letter) => letter.to_string(),
            Self::Class(class) => class.pattern(),
        }
    }
}

impl Shape {
    pub fn of(text: &str) -> Option<Self> {
        let positions: Vec<Position> = text
            .chars()
            .take(MAX_LENGTH + 1)
            .map(Position::of)
            .collect();
        (positions.len() <= MAX_LENGTH).then_some(Self(positions))
    }

    pub fn widen(&mut self, text: &str) -> bool {
        let mut letters = text.chars();
        let fits = self.0.iter_mut().all(|position| {
            let wider = letters.next().and_then(|letter| position.widen(letter));
            wider.map(|wider| *position = wider).is_some()
        });
        fits && letters.next().is_none()
    }

    pub fn digits_only(&self) -> Option<usize> {
        let only_digits = Position::Class(Class {
            digit: true,
            ..Class::default()
        });
        self.0
            .iter()
            .all(|position| *position == only_digits)
            .then_some(self.0.len())
    }

    pub fn has_digits(&self) -> bool {
        self.0
            .iter()
            .any(|position| matches!(position, Position::Class(class) if class.digit))
    }

    fn is_an_acronym(&self) -> bool {
        self.0.iter().all(|position| match position {
            Position::Always(letter) => letter.is_ascii_uppercase(),
            Position::Class(class) => class.upper && !class.digit && !class.lower,
        })
    }

    pub fn pattern(&self) -> Option<String> {
        if !self.has_digits() && !self.is_an_acronym() {
            return None;
        }
        let mut pattern = String::new();
        for run in self.0.chunk_by(|left, right| left == right) {
            let piece = run[0].pattern();
            match (run[0], run.len()) {
                (_, 1) => pattern.push_str(&piece),
                (Position::Always(_), length) => pattern.push_str(&piece.repeat(length)),
                (Position::Class(_), length) => pattern.push_str(&format!("{piece}{{{length}}}")),
            }
        }
        Some(pattern)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pattern(values: &[&str]) -> Option<String> {
        let mut shape = Shape::of(values[0])?;
        values[1..]
            .iter()
            .all(|value| shape.widen(value))
            .then(|| shape.pattern())
            .flatten()
    }

    #[test]
    fn describes_codes_of_a_fixed_shape() {
        for (values, expected) in [
            (vec!["SO-000101", "SO-000102"], r"SO-\d{6}"),
            (vec!["AB12", "CD34"], r"[A-Z]{2}\d{2}"),
            (vec!["SP", "RJ", "SC"], "[A-Z]{2}"),
            (vec!["(11) 5550-1", "(21) 5550-2"], r"\(\d{2}\) \d{4}-\d"),
            (vec!["9f", "a0", "bc"], "[0-9a-z]{2}"),
            (vec!["A.1", "B.2"], r"[A-Z]\.\d"),
        ] {
            assert_eq!(pattern(&values).as_deref(), Some(expected), "{values:?}");
        }
    }

    #[test]
    fn does_not_mistake_words_for_codes() {
        for values in [
            vec!["Ana", "Leo"],
            vec!["blue", "pink"],
            vec!["S\u{e3}o", "Sul"],
            vec!["AB1", "AB12"],
            vec!["A-1", "A/1"],
        ] {
            assert_eq!(pattern(&values), None, "{values:?}");
        }
        assert_eq!(pattern(&["1".repeat(41).as_str()]), None);
    }
}
