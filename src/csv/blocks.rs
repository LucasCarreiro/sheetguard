use std::io::{self, Read};

use memchr::{memchr, memchr_iter, memrchr2};

use super::{MAX_RECORD_BYTES, Parser, QUOTE, ReadError, Reader, Record};

const MAX_RAW_RECORD_BYTES: usize = 3 * MAX_RECORD_BYTES + 3;

#[derive(Debug)]
pub struct Block {
    bytes: Vec<u8>,
    start: usize,
    parser: Parser,
}

impl Block {
    pub fn reader(&self) -> Reader<&[u8]> {
        Reader {
            input: &self.bytes[self.start..],
            parser: self.parser.clone(),
        }
    }

    pub fn take_record(&mut self, record: &mut Record) -> Result<bool, ReadError> {
        let mut reader = self.reader();
        let found = reader.read(record);
        let Reader { input, parser } = reader;
        self.start = self.bytes.len() - input.len();
        self.parser = parser;
        found
    }

    pub fn blank_lines(&self) -> u64 {
        self.parser.blank_lines
    }
}

#[derive(Debug)]
pub struct Blocks<R> {
    input: R,
    size: usize,
    parser: Parser,
    unfinished: Vec<u8>,
    done: bool,
}

impl<R: Read> Blocks<R> {
    pub fn new(input: R, delimiter: u8, size: usize) -> Self {
        Self {
            input,
            size,
            parser: Parser::new(delimiter),
            unfinished: Vec::new(),
            done: false,
        }
    }

    fn read_block(&mut self) -> io::Result<Block> {
        let mut bytes = std::mem::take(&mut self.unfinished);
        let mut rows = RowEnds::new(self.parser.delimiter);
        while rows.last == 0 && !self.done {
            bytes.reserve(self.size);
            let mut wanted = self.input.by_ref().take(self.size as u64);
            self.done = wanted.read_to_end(&mut bytes)? == 0;
            rows.scan(&bytes);
            self.done |= rows.last == 0 && bytes.len() > MAX_RAW_RECORD_BYTES;
        }
        if !self.done {
            self.unfinished = bytes.split_off(rows.last);
        }
        let parser = self.parser.clone();
        self.parser.skip_lines(&bytes);
        Ok(Block {
            bytes,
            start: 0,
            parser,
        })
    }
}

impl<R: Read> Iterator for Blocks<R> {
    type Item = io::Result<Block>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let block = self.read_block();
        self.done |= block.is_err();
        match block {
            Ok(block) if block.bytes.is_empty() => None,
            block => Some(block),
        }
    }
}

impl Parser {
    fn skip_lines(&mut self, bytes: &[u8]) {
        let line_feeds = memchr_iter(b'\n', bytes).count();
        let lone_returns = memchr_iter(b'\r', bytes)
            .filter(|&at| bytes.get(at + 1) != Some(&b'\n'))
            .count();
        let already_counted = self.after_cr && bytes.first() == Some(&b'\n');
        self.line += (line_feeds + lone_returns) as u64 - u64::from(already_counted);
        self.after_cr = bytes.last() == Some(&b'\r');
    }
}

#[derive(Debug)]
struct RowEnds {
    delimiter: u8,
    at: usize,
    is_quoted: bool,
    last: usize,
}

impl RowEnds {
    fn new(delimiter: u8) -> Self {
        Self {
            delimiter,
            at: 0,
            is_quoted: false,
            last: 0,
        }
    }

    fn scan(&mut self, bytes: &[u8]) {
        while self.at < bytes.len() {
            let quote = memchr(QUOTE, &bytes[self.at..]).map(|offset| self.at + offset);
            if self.is_quoted {
                let Some(quote) = quote else {
                    self.at = bytes.len();
                    return;
                };
                let Some(&next) = bytes.get(quote + 1) else {
                    self.at = quote;
                    return;
                };
                self.is_quoted = next == QUOTE;
                self.at = quote + 1 + usize::from(next == QUOTE);
            } else {
                let end = quote.unwrap_or(bytes.len());
                if let Some(newline) = memrchr2(b'\n', b'\r', &bytes[self.at..end]) {
                    self.last = self.at + newline + 1;
                }
                self.is_quoted = quote.is_some_and(|quote| self.starts_field(bytes, quote));
                self.at = bytes.len().min(end + 1);
            }
        }
    }

    fn starts_field(&self, bytes: &[u8], at: usize) -> bool {
        match at.checked_sub(1).map(|before| bytes[before]) {
            None | Some(b'\n' | b'\r') => true,
            Some(before) => before == self.delimiter,
        }
    }
}
