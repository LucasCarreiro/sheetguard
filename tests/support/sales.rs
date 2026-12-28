use std::collections::BTreeMap;

use proptest::prelude::*;
use proptest::sample::select;
use sheetguard::Rule;

const COLUMNS: [&str; 6] = ["note", "code", "units", "price", "sold", "channel"];
const NOTE: usize = 0;
const CODE: usize = 1;
const UNITS: usize = 2;
const PRICE: usize = 3;
const SOLD: usize = 4;
const CHANNEL: usize = 5;

const NOTE_PIECES: [&str; 15] = [
    "a", "7", " ", ",", ";", "\t", "|", "\"", "'", "\n", "\r\n", "\r", "\u{e9}", "\u{20ac}", "=1+",
];

pub type Findings = BTreeMap<(String, Rule), Vec<u64>>;

#[derive(Debug, Clone, Copy)]
pub struct Notation {
    delimiter: char,
    decimal: char,
    thousands: Option<char>,
    pub ending: &'static str,
    is_windows_1252: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum Defect {
    Empty(usize),
    NotNumber,
    NotDate,
    TooManyUnits,
    TooExpensive,
    TooManyDecimals,
    TooLate,
    LowercaseCode,
    OtherChannel,
    LongNote,
    CellLost,
    CellAdded,
    NullByte,
    TextAfterQuote,
    HeaderAgain,
}

#[derive(Debug, Clone)]
pub struct Sale {
    note: Vec<&'static str>,
    code: u32,
    units: u32,
    cents: u32,
    sold: (u32, u32),
    channel: &'static str,
    quoted: [bool; COLUMNS.len()],
    pub defect: Option<Defect>,
}

#[derive(Debug)]
pub struct Delivery {
    pub contract: String,
    pub file: Vec<u8>,
    pub row_ends: Vec<usize>,
    pub expected: Findings,
}

pub fn notation() -> impl Strategy<Value = Notation> {
    (
        select(vec![',', ';', '\t', '|']),
        select(vec![
            ('.', None),
            (',', None),
            ('.', Some(',')),
            (',', Some('.')),
            (',', Some(' ')),
        ]),
        select(vec!["\n", "\r\n", "\r"]),
        any::<bool>(),
    )
        .prop_map(
            |(delimiter, (decimal, thousands), ending, is_windows_1252)| Notation {
                delimiter,
                decimal,
                thousands,
                ending,
                is_windows_1252,
            },
        )
}

fn defect() -> impl Strategy<Value = Defect> {
    prop_oneof![
        (CODE..COLUMNS.len()).prop_map(Defect::Empty),
        select(vec![
            Defect::NotNumber,
            Defect::NotDate,
            Defect::TooManyUnits,
            Defect::TooExpensive,
            Defect::TooManyDecimals,
            Defect::TooLate,
            Defect::LowercaseCode,
            Defect::OtherChannel,
            Defect::LongNote,
            Defect::CellLost,
            Defect::CellAdded,
            Defect::NullByte,
            Defect::TextAfterQuote,
            Defect::HeaderAgain,
        ]),
    ]
}

pub fn good_sale() -> impl Strategy<Value = Sale> {
    sale(Just(None))
}

pub fn any_sale() -> impl Strategy<Value = Sale> {
    sale(proptest::option::weighted(0.3, defect()))
}

fn sale(defect: impl Strategy<Value = Option<Defect>>) -> impl Strategy<Value = Sale> {
    (
        proptest::collection::vec(select(&NOTE_PIECES), 0..6),
        0..1_000_u32,
        1..=20_000_u32,
        1..=2_000_000_u32,
        (1..=28_u32, 1..=12_u32),
        select(vec!["web", "store"]),
        any::<[bool; COLUMNS.len()]>(),
        defect,
    )
        .prop_map(
            |(note, code, units, cents, sold, channel, quoted, defect)| Sale {
                note,
                code,
                units,
                cents,
                sold,
                channel,
                quoted,
                defect,
            },
        )
}

impl Notation {
    fn contract(self) -> String {
        let encoding = if self.is_windows_1252 {
            "windows-1252"
        } else {
            "utf-8"
        };
        let thousands = self.thousands.map_or(String::new(), |separator| {
            format!("thousands_separator = '{separator}'\n")
        });
        format!(
            r#"[file]
delimiter = "{}"
decimal_separator = "{}"
{thousands}encoding = "{encoding}"
final_newline = true

[[column]]
name = "note"
type = "text"
required = false
max_length = 15

[[column]]
name = "code"
type = "text"
pattern = 'S\d{{3}}'

[[column]]
name = "units"
type = "integer"
min = 1
max = 20000

[[column]]
name = "price"
type = "decimal"
max = 20000
max_decimals = 2

[[column]]
name = "sold"
type = "date"
format = "DD/MM/YYYY"
max = 2026-12-31

[[column]]
name = "channel"
type = "text"
one_of = ["web", "store"]
"#,
            self.delimiter.escape_default(),
            self.decimal
        )
    }

    fn grouped(self, number: u32) -> String {
        match self.thousands {
            Some(separator) if number >= 1_000 => {
                format!("{}{separator}{:03}", number / 1_000, number % 1_000)
            }
            _ => number.to_string(),
        }
    }

    fn write_cell(self, text: &str, is_quoted: bool) -> String {
        let is_special = |letter| matches!(letter, '"' | '\n' | '\r') || letter == self.delimiter;
        if is_quoted || text.contains(is_special) {
            format!("\"{}\"", text.replace('"', "\"\""))
        } else {
            text.to_owned()
        }
    }

    fn encode(self, text: &str) -> Vec<u8> {
        if !self.is_windows_1252 {
            return text.as_bytes().to_vec();
        }
        let encoded = text.chars().map(|letter| match letter {
            '\u{e9}' => 0xE9,
            '\u{20ac}' => 0x80,
            other => u8::try_from(other).unwrap(),
        });
        encoded.collect()
    }
}

impl Sale {
    fn cells(&self, notation: Notation) -> Vec<String> {
        let (day, month) = self.sold;
        let price = |whole: u32, decimals: &str| {
            format!("{}{}{decimals}", notation.grouped(whole), notation.decimal)
        };
        let mut cells = vec![
            self.note.concat(),
            format!("S{:03}", self.code),
            notation.grouped(self.units),
            price(self.cents / 100, &format!("{:02}", self.cents % 100)),
            format!("{day:02}/{month:02}/2026"),
            self.channel.to_owned(),
        ];
        match self.defect {
            None | Some(Defect::TextAfterQuote) => {}
            Some(Defect::Empty(column)) => cells[column].clear(),
            Some(Defect::NotNumber) => cells[UNITS].push('x'),
            Some(Defect::NotDate) => cells[SOLD] = format!("31/02/20{day:02}"),
            Some(Defect::TooManyUnits) => cells[UNITS] = notation.grouped(20_000 + day),
            Some(Defect::TooExpensive) => cells[PRICE] = price(20_000, "01"),
            Some(Defect::TooManyDecimals) => cells[PRICE] = price(day, "005"),
            Some(Defect::TooLate) => cells[SOLD] = format!("{day:02}/{month:02}/2027"),
            Some(Defect::LowercaseCode) => cells[CODE] = cells[CODE].to_lowercase(),
            Some(Defect::OtherChannel) => cells[CHANNEL].push('s'),
            Some(Defect::LongNote) => cells[NOTE] = "\u{e9}".repeat(16),
            Some(Defect::CellLost) => drop(cells.pop()),
            Some(Defect::CellAdded) => cells.push(String::new()),
            Some(Defect::NullByte) => cells[CODE].push('\0'),
            Some(Defect::HeaderAgain) => cells = COLUMNS.map(str::to_owned).to_vec(),
        }
        cells
    }

    fn write(&self, notation: Notation) -> String {
        let quoted = self.quoted.iter().chain([&false]);
        let cells = self.cells(notation).into_iter().zip(quoted);
        let mut written: Vec<String> = cells
            .map(|(cell, &is_quoted)| notation.write_cell(&cell, is_quoted))
            .collect();
        if matches!(self.defect, Some(Defect::TextAfterQuote)) {
            written[CHANNEL] = format!("\"{}\"x", self.channel);
        }
        written.join(&notation.delimiter.to_string())
    }
}

impl Defect {
    fn finding(self) -> (Option<usize>, Rule) {
        match self {
            Self::Empty(column) => (Some(column), Rule::Required),
            Self::NotNumber => (Some(UNITS), Rule::Type),
            Self::NotDate => (Some(SOLD), Rule::Type),
            Self::TooManyUnits => (Some(UNITS), Rule::Range),
            Self::TooExpensive => (Some(PRICE), Rule::Range),
            Self::TooManyDecimals => (Some(PRICE), Rule::Decimals),
            Self::TooLate => (Some(SOLD), Rule::Range),
            Self::LowercaseCode => (Some(CODE), Rule::Pattern),
            Self::OtherChannel => (Some(CHANNEL), Rule::OneOf),
            Self::LongNote => (Some(NOTE), Rule::Length),
            Self::CellLost | Self::CellAdded => (None, Rule::FieldCount),
            Self::NullByte => (None, Rule::NullBytes),
            Self::TextAfterQuote => (None, Rule::Quoting),
            Self::HeaderAgain => (None, Rule::RepeatedHeader),
        }
    }

    fn is_after_the_note(self) -> bool {
        match self.finding() {
            (None, rule) => rule == Rule::Quoting,
            (Some(column), _) => column != NOTE,
        }
    }
}

fn line_breaks(text: &str) -> u64 {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    text.matches('\n').count() as u64
}

pub fn deliver(notation: Notation, sales: &[Sale]) -> Delivery {
    let mut file = notation.encode(&COLUMNS.join(&notation.delimiter.to_string()));
    file.extend(notation.ending.as_bytes());
    let mut line = 2;
    let mut row_ends = Vec::new();
    let mut expected = Findings::new();
    for sale in sales {
        let row = sale.write(notation);
        if let Some(defect) = sale.defect {
            let (column, rule) = defect.finding();
            let subject = column.map_or("rows", |column| COLUMNS[column]).to_owned();
            let offset = if defect.is_after_the_note() {
                line_breaks(&row)
            } else {
                0
            };
            let lines = expected.entry((subject, rule)).or_default();
            lines.push(line + offset);
        }
        file.extend(notation.encode(&row));
        file.extend(notation.ending.as_bytes());
        row_ends.push(file.len());
        line += line_breaks(&row) + 1;
    }
    Delivery {
        contract: notation.contract(),
        file,
        row_ends,
        expected,
    }
}
