mod blocks;

use std::io::{self, BufRead};

use memchr::memchr_iter;

pub use blocks::{Block, Blocks};

pub const MAX_RECORD_BYTES: usize = 4 * 1024 * 1024;

const QUOTE: u8 = b'"';

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("the quote opened at {0} is never closed")]
    UnclosedQuote(OpenQuote),
    #[error("the row starting at line {line} does not end within {MAX_RECORD_BYTES} bytes")]
    RecordTooLong { line: u64, cause: Option<LongRow> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LongRow {
    OpenQuote(OpenQuote),
    NullBytes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("line {line}, column {column}")]
pub struct OpenQuote {
    pub line: u64,
    pub column: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Misquote {
    #[error("text after the closing quote")]
    TextAfterQuote,
    #[error("quote inside an unquoted cell")]
    QuoteInsideText,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Damage {
    NullBytes,
    FieldCount,
    RepeatedHeader,
}

#[derive(Debug, Default)]
pub struct Record {
    bytes: Vec<u8>,
    ends: Vec<usize>,
    lines: Vec<u64>,
    misquoted: Vec<(usize, Misquote)>,
    last_line: u64,
    is_unfinished: bool,
}

impl Record {
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn field(&self, index: usize) -> &[u8] {
        let Some(&end) = self.ends.get(index) else {
            return &[];
        };
        let start = match index {
            0 => 0,
            _ => self.ends[index - 1],
        };
        &self.bytes[start..end]
    }

    pub fn fields(&self) -> impl Iterator<Item = &[u8]> {
        (0..self.len()).map(|index| self.field(index))
    }

    pub fn line(&self, index: usize) -> u64 {
        self.lines.get(index).copied().unwrap_or(self.last_line)
    }

    pub fn first_line(&self) -> u64 {
        self.line(0)
    }

    pub fn last_line(&self) -> u64 {
        self.last_line
    }

    pub fn misquoted(&self) -> &[(usize, Misquote)] {
        &self.misquoted
    }

    pub fn is_misquoted(&self, index: usize) -> bool {
        let place = self
            .misquoted
            .binary_search_by_key(&index, |(field, _)| *field);
        place.is_ok()
    }

    pub fn is_unfinished(&self) -> bool {
        self.is_unfinished
    }

    pub fn null_bytes(&self) -> usize {
        memchr_iter(0, &self.bytes).count()
    }

    pub fn damage(&self, header: &Self) -> Option<Damage> {
        if self.null_bytes() > 0 {
            Some(Damage::NullBytes)
        } else if self.len() != header.len() {
            Some(Damage::FieldCount)
        } else if self.len() > 1 && self.bytes == header.bytes && self.ends == header.ends {
            Some(Damage::RepeatedHeader)
        } else {
            None
        }
    }

    fn size(&self) -> usize {
        self.bytes.len() + self.ends.len()
    }

    fn clear(&mut self) {
        self.bytes.clear();
        self.ends.clear();
        self.lines.clear();
        self.misquoted.clear();
        self.is_unfinished = false;
    }

    fn end_field(&mut self) {
        self.ends.push(self.bytes.len());
    }

    fn mark_misquoted(&mut self, misquote: Misquote) {
        let field = self.len();
        if !self.is_misquoted(field) {
            self.misquoted.push((field, misquote));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    RecordStart,
    FieldStart,
    Unquoted,
    Quoted,
    QuoteInQuoted,
}

#[derive(Debug, Clone)]
struct Parser {
    delimiter: u8,
    state: State,
    line: u64,
    after_cr: bool,
    quote_line: u64,
    blank_lines: u64,
}

impl Parser {
    fn new(delimiter: u8) -> Self {
        Self {
            delimiter,
            state: State::RecordStart,
            line: 1,
            after_cr: false,
            quote_line: 0,
            blank_lines: 0,
        }
    }

    fn feed(&mut self, input: &[u8], record: &mut Record) -> (usize, bool) {
        let mut at = 0;
        while record.size() <= MAX_RECORD_BYTES
            && let Some(&byte) = input.get(at)
        {
            match self.state {
                State::RecordStart => match byte {
                    b'\n' if self.after_cr => {
                        self.after_cr = false;
                        at += 1;
                    }
                    b'\r' | b'\n' => {
                        self.blank_lines += 1;
                        self.end_line(byte);
                        at += 1;
                    }
                    _ => {
                        self.after_cr = false;
                        self.start_field(record);
                    }
                },
                State::FieldStart if byte == QUOTE => {
                    self.quote_line = self.line;
                    self.state = State::Quoted;
                    at += 1;
                }
                State::FieldStart => self.state = State::Unquoted,
                State::Unquoted => {
                    let rest = &input[at..];
                    let run = rest
                        .iter()
                        .position(|&byte| self.ends_field(byte))
                        .unwrap_or(rest.len());
                    if rest[..run].contains(&QUOTE) {
                        record.mark_misquoted(Misquote::QuoteInsideText);
                    }
                    record.bytes.extend_from_slice(&rest[..run]);
                    at += run;
                    if let Some(&byte) = input.get(at) {
                        at += 1;
                        if self.end_field(byte, record) {
                            return (at, true);
                        }
                    }
                }
                State::Quoted => {
                    let rest = &input[at..];
                    let run = rest
                        .iter()
                        .position(|&byte| matches!(byte, QUOTE | b'\r' | b'\n'))
                        .unwrap_or(rest.len());
                    if run > 0 {
                        record.bytes.extend_from_slice(&rest[..run]);
                        self.after_cr = false;
                        at += run;
                    } else if byte == QUOTE {
                        self.after_cr = false;
                        self.state = State::QuoteInQuoted;
                        at += 1;
                    } else {
                        record.bytes.push(byte);
                        self.end_line(byte);
                        at += 1;
                    }
                }
                State::QuoteInQuoted if byte == QUOTE => {
                    record.bytes.push(QUOTE);
                    self.state = State::Quoted;
                    at += 1;
                }
                State::QuoteInQuoted => {
                    if !self.ends_field(byte) {
                        record.mark_misquoted(Misquote::TextAfterQuote);
                    }
                    self.state = State::Unquoted;
                }
            }
        }
        (at, false)
    }

    fn finish(&mut self, record: &mut Record) -> Result<bool, ReadError> {
        if let Some(quote) = self.open_quote(record) {
            return Err(ReadError::UnclosedQuote(quote));
        }
        if self.state == State::RecordStart {
            return Ok(false);
        }
        record.end_field();
        record.last_line = self.line;
        record.is_unfinished = true;
        self.state = State::RecordStart;
        Ok(true)
    }

    fn open_quote(&self, record: &Record) -> Option<OpenQuote> {
        (self.state == State::Quoted).then(|| OpenQuote {
            line: self.quote_line,
            column: record.len() + 1,
        })
    }

    fn ends_field(&self, byte: u8) -> bool {
        byte == self.delimiter || byte == b'\n' || byte == b'\r'
    }

    fn start_field(&mut self, record: &mut Record) {
        record.lines.push(self.line);
        self.state = State::FieldStart;
    }

    fn end_field(&mut self, byte: u8, record: &mut Record) -> bool {
        record.end_field();
        if byte == self.delimiter {
            self.start_field(record);
            return false;
        }
        record.last_line = self.line;
        self.end_line(byte);
        self.state = State::RecordStart;
        true
    }

    fn end_line(&mut self, byte: u8) {
        if byte == b'\r' || !self.after_cr {
            self.line += 1;
        }
        self.after_cr = byte == b'\r';
    }
}

#[derive(Debug)]
pub struct Reader<R> {
    input: R,
    parser: Parser,
}

impl<R: BufRead> Reader<R> {
    pub fn new(input: R, delimiter: u8) -> Self {
        Self {
            input,
            parser: Parser::new(delimiter),
        }
    }

    pub fn read(&mut self, record: &mut Record) -> Result<bool, ReadError> {
        record.clear();
        loop {
            let input = match self.input.fill_buf() {
                Ok(input) => input,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error.into()),
            };
            if input.is_empty() {
                return self.parser.finish(record);
            }
            let (used, complete) = self.parser.feed(input, record);
            self.input.consume(used);
            if record.size() > MAX_RECORD_BYTES {
                let null_bytes = (record.null_bytes() > 0).then_some(LongRow::NullBytes);
                let open_quote = self.parser.open_quote(record).map(LongRow::OpenQuote);
                return Err(ReadError::RecordTooLong {
                    line: record.first_line(),
                    cause: null_bytes.or(open_quote),
                });
            }
            if complete {
                return Ok(true);
            }
        }
    }

    pub fn blank_lines(&self) -> u64 {
        self.parser.blank_lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    type Row = (u64, Vec<String>, Vec<usize>);

    fn read_with_buffer(input: &[u8], delimiter: u8, capacity: usize) -> Vec<Row> {
        let input = BufReader::with_capacity(capacity, input);
        let (rows, _, error) = read_all(Reader::new(input, delimiter));
        assert_eq!(error, None);
        rows
    }

    type Outcome = (Vec<Row>, u64, Option<String>);

    fn read_all<R: BufRead>(mut reader: Reader<R>) -> Outcome {
        let mut record = Record::default();
        let mut rows = Vec::new();
        let error = loop {
            match reader.read(&mut record) {
                Ok(true) => {}
                Ok(false) => break None,
                Err(error) => break Some(format!("{error:?}")),
            }
            let shown = |field: &[u8]| String::from_utf8_lossy(field).into_owned();
            let misquoted = record.misquoted().iter().map(|(field, _)| *field).collect();
            rows.push((
                record.first_line(),
                record.fields().map(shown).collect(),
                misquoted,
            ));
        };
        (rows, reader.blank_lines(), error)
    }

    fn read_in_blocks(input: &[u8], delimiter: u8, size: usize) -> Outcome {
        let mut all = Outcome::default();
        for block in Blocks::new(input, delimiter, size) {
            assert_eq!(all.2, None, "a block after the end");
            let (rows, blank_lines, error) = read_all(block.unwrap().reader());
            all.0.extend(rows);
            all.1 += blank_lines;
            all.2 = error;
        }
        all
    }

    fn read(input: &str) -> Vec<Row> {
        read_with_buffer(input.as_bytes(), b',', 1024)
    }

    fn row(line: u64, fields: &[&str]) -> Row {
        let fields = fields.iter().map(|field| field.to_string()).collect();
        (line, fields, Vec::new())
    }

    #[test]
    fn splits_fields_and_keeps_empty_ones() {
        assert_eq!(
            read("a,b,c\n1,,3\n,,\n"),
            [
                row(1, &["a", "b", "c"]),
                row(2, &["1", "", "3"]),
                row(3, &["", "", ""]),
            ]
        );
    }

    #[test]
    fn accepts_a_last_line_without_a_newline() {
        assert_eq!(read("a,b\n1,"), [row(1, &["a", "b"]), row(2, &["1", ""])]);
        assert_eq!(read("a\n\"x\""), [row(1, &["a"]), row(2, &["x"])]);
    }

    #[test]
    fn counts_every_line_ending_once() {
        for ending in ["\n", "\r\n", "\r"] {
            let input = ["a,b", "", "1,\"x", "y\"", "2,z", ""].join(ending);
            let multiline = format!("x{ending}y");
            assert_eq!(
                read(&input),
                [
                    row(1, &["a", "b"]),
                    row(3, &["1", &multiline]),
                    row(5, &["2", "z"]),
                ],
                "{ending:?}"
            );
        }
    }

    #[test]
    fn reports_the_line_where_each_field_starts() {
        let mut reader = Reader::new(&b"\"a\nb\",c,\"d\n\ne\",f\n"[..], b',');
        let mut record = Record::default();
        assert!(reader.read(&mut record).unwrap());
        let lines: Vec<u64> = (0..record.len()).map(|index| record.line(index)).collect();
        assert_eq!(lines, [1, 2, 2, 4]);
        assert_eq!((record.first_line(), record.last_line()), (1, 4));
    }

    #[test]
    fn unescapes_doubled_quotes() {
        assert_eq!(
            read("\"say \"\"hi\"\"\",\"\",\"\"\"\"\n"),
            [row(1, &["say \"hi\"", "", "\""])]
        );
    }

    #[test]
    fn marks_quotes_that_programs_read_in_different_ways() {
        let mut reader = Reader::new(&b"1,\"ab\"c\"d,5\" x 7\",\"\"\n"[..], b',');
        let mut record = Record::default();
        assert!(reader.read(&mut record).unwrap());
        assert_eq!(
            record.misquoted(),
            [
                (1, Misquote::TextAfterQuote),
                (2, Misquote::QuoteInsideText)
            ]
        );
        assert_eq!(record.field(1), b"abc\"d");
        assert_eq!(record.field(2), b"5\" x 7\"");
    }

    #[test]
    fn counts_blank_lines_without_returning_them() {
        let mut reader = Reader::new(&b"\r\na\r\n\r\n\n1\r\n\r\n"[..], b',');
        let mut record = Record::default();
        let mut lines = Vec::new();
        while reader.read(&mut record).unwrap() {
            lines.push(record.first_line());
        }
        assert_eq!(lines, [2, 5]);
        assert_eq!(reader.blank_lines(), 4);
    }

    #[test]
    fn points_at_the_opening_of_an_unclosed_quote() {
        let mut reader = Reader::new(&b"a,b\n1,2\n3,\"4\n5,6\n7,8\n"[..], b',');
        let mut record = Record::default();
        assert!(reader.read(&mut record).unwrap());
        assert!(reader.read(&mut record).unwrap());
        assert!(matches!(
            reader.read(&mut record),
            Err(ReadError::UnclosedQuote(OpenQuote { line: 3, column: 2 }))
        ));
    }

    #[test]
    fn gives_up_on_oversized_rows_instead_of_growing_without_limit() {
        let filler = "x".repeat(2 * MAX_RECORD_BYTES);
        let open_quote = LongRow::OpenQuote(OpenQuote { line: 3, column: 2 });
        for (quote, expected) in [("", None), ("\"", Some(open_quote))] {
            let input = format!("a,b\n\n1,{quote}{filler}{quote}\n");
            let mut reader = Reader::new(BufReader::new(input.as_bytes()), b',');
            let mut record = Record::default();
            assert!(reader.read(&mut record).unwrap());
            match reader.read(&mut record) {
                Err(ReadError::RecordTooLong { line, cause }) => {
                    assert_eq!((line, cause), (3, expected));
                }
                other => panic!("{other:?}"),
            }
            assert!(record.bytes.capacity() < 2 * MAX_RECORD_BYTES + 1);
        }
    }

    #[test]
    fn counts_empty_fields_towards_the_row_limit() {
        let input = ",".repeat(2 * MAX_RECORD_BYTES);
        let mut reader = Reader::new(BufReader::new(input.as_bytes()), b',');
        assert!(matches!(
            reader.read(&mut Record::default()),
            Err(ReadError::RecordTooLong {
                line: 1,
                cause: None
            })
        ));
    }

    struct Xorshift(u64);

    impl Xorshift {
        fn below(&mut self, limit: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % limit as u64) as usize
        }
    }

    fn random_document(random: &mut Xorshift) -> Vec<u8> {
        let pieces = ["a", "bc", "\u{e9}", " ", "\"\"", "1"];
        let quoted_pieces = ["a", ";", "\n", "\r\n", "\r", "\"\"", " ", "\u{e9}"];
        let endings = ["\n", "\r\n", "\r", "\n\n"];
        let mut document = String::new();
        for _ in 0..random.below(8) {
            for field in 0..=random.below(4) {
                if field > 0 {
                    document.push(';');
                }
                if random.below(2) == 0 {
                    document.push('x');
                    for _ in 0..random.below(4) {
                        document.push_str(pieces[random.below(pieces.len())]);
                    }
                } else {
                    document.push('"');
                    for _ in 0..random.below(5) {
                        document.push_str(quoted_pieces[random.below(quoted_pieces.len())]);
                    }
                    document.push('"');
                    if random.below(4) == 0 {
                        document.push_str("z\"y");
                    }
                }
            }
            document.push_str(endings[random.below(endings.len())]);
        }
        document.into_bytes()
    }

    #[test]
    fn agrees_with_the_csv_crate_whatever_the_buffer_size() {
        let mut random = Xorshift(0x9E37_79B9_7F4A_7C15);
        let mut misquoted_rows = 0;
        for _ in 0..2_000 {
            let document = random_document(&mut random);
            let expected: Vec<Vec<String>> = csv::ReaderBuilder::new()
                .delimiter(b';')
                .has_headers(false)
                .flexible(true)
                .from_reader(document.as_slice())
                .records()
                .map(|record| record.unwrap().iter().map(str::to_owned).collect())
                .collect();
            let whole = read_with_buffer(&document, b';', 4096);
            let fields: Vec<Vec<String>> = whole.iter().map(|(_, row, _)| row.clone()).collect();
            misquoted_rows += whole
                .iter()
                .filter(|(_, _, fields)| !fields.is_empty())
                .count();
            let shown = String::from_utf8_lossy(&document).into_owned();
            assert_eq!(fields, expected, "{shown:?}");
            for capacity in [1, 2, 3, 7] {
                assert_eq!(
                    read_with_buffer(&document, b';', capacity),
                    whole,
                    "{shown:?} read {capacity} bytes at a time"
                );
            }
        }
        assert!(misquoted_rows > 100);
    }

    #[test]
    fn reads_the_same_rows_when_the_file_is_cut_into_blocks() {
        let mut random = Xorshift(0x2545_F491_4F6C_DD1D);
        let (mut unclosed, mut misquoted) = (0, 0);
        for _ in 0..4_000 {
            let mut document = random_document(&mut random);
            if random.below(3) == 0 {
                document.truncate(random.below(document.len() + 1));
            }
            let whole = read_all(Reader::new(document.as_slice(), b';'));
            unclosed += usize::from(whole.2.is_some());
            misquoted += usize::from(whole.0.iter().any(|(_, _, fields)| !fields.is_empty()));
            for size in [1, 2, 3, 8, 21, 4_096] {
                assert_eq!(
                    read_in_blocks(&document, b';', size),
                    whole,
                    "{:?} in blocks of {size}",
                    String::from_utf8_lossy(&document)
                );
            }
        }
        assert!(unclosed > 100 && misquoted > 100);
    }

    #[test]
    fn finds_the_same_oversized_row_in_blocks() {
        for (opening, unit) in [("", "\"\";"), ("\"", "a\n")] {
            let filler = unit.repeat(MAX_RECORD_BYTES);
            let document = format!("a;b\n1;2\n3;{opening}{filler}{opening}\n4;5\n");
            let whole = read_all(Reader::new(document.as_bytes(), b';'));
            let blocks = read_in_blocks(document.as_bytes(), b';', 1 << 20);
            assert!(whole == blocks);
            assert!(whole.2.unwrap().starts_with("RecordTooLong { line: 3"));
        }
    }
}
