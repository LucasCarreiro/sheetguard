use std::io::{self, BufRead, Cursor, Read};

use crate::csv::{Reader, Record};

const SNIFFED_BYTES: u64 = 64 * 1024;
const DELIMITERS: [u8; 4] = *b",;\t|";
const EVERY_ROW: u64 = 1_000;

#[derive(Debug, Clone, Copy)]
struct Fit {
    delimiter: u8,
    width: usize,
    agreement: u64,
}

pub fn sniff_delimiter<R: BufRead>(mut input: R) -> io::Result<(u8, impl BufRead)> {
    let mut start = Vec::new();
    input.by_ref().take(SNIFFED_BYTES).read_to_end(&mut start)?;
    let is_whole = (start.len() as u64) < SNIFFED_BYTES;
    let delimiter = best_delimiter(&start, is_whole);
    Ok((delimiter, Cursor::new(start).chain(input)))
}

fn best_delimiter(start: &[u8], is_whole: bool) -> u8 {
    let fits = DELIMITERS.map(|delimiter| measure(start, is_whole, delimiter));
    let splits_most_rows = |fit: &&Fit| fit.width > 1 && fit.agreement > EVERY_ROW / 2;
    let better = |best: Fit, next: &Fit| {
        if (next.agreement, next.width) > (best.agreement, best.width) {
            *next
        } else {
            best
        }
    };
    let mut candidates = fits.iter().filter(splits_most_rows);
    match candidates.next() {
        Some(&first) => candidates.fold(first, better).delimiter,
        None => fits.iter().fold(fits[0], better).delimiter,
    }
}

fn measure(start: &[u8], is_whole: bool, delimiter: u8) -> Fit {
    let mut reader = Reader::new(start, delimiter);
    let mut record = Record::default();
    let mut widths = Vec::new();
    while let Ok(true) = reader.read(&mut record) {
        widths.push(record.misquoted().is_empty().then_some(record.len()));
    }
    if !is_whole && widths.len() > 1 {
        widths.pop();
    }
    let header = widths.first().copied().flatten();
    let same = widths.iter().filter(|width| **width == header).count() as u64;
    Fit {
        delimiter,
        width: header.unwrap_or(1),
        agreement: match (header, widths.len() as u64) {
            (None, _) | (_, 0) => 0,
            (Some(_), rows) => same * EVERY_ROW / rows,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sniffed(text: &str) -> char {
        best_delimiter(text.as_bytes(), true).into()
    }

    #[test]
    fn picks_the_delimiter_that_splits_every_row_like_the_header() {
        for (text, expected) in [
            ("a,b\n1,2\n", ','),
            ("a;b\n1,5;2,5\n", ';'),
            ("a\tb,c\n1\t2,3\n4\t5\n", '\t'),
            ("a|b\n\"x|y\"|2\n", '|'),
            ("a,b,c\n\"1;2\",3,4\n\"5;6\",7,8\n", ','),
        ] {
            assert_eq!(sniffed(text), expected, "{text:?}");
        }
    }

    #[test]
    fn keeps_the_obvious_delimiter_when_a_row_is_broken() {
        assert_eq!(sniffed("a;b;c\n1;2;3\n1;2\n4;5;6\n"), ';');
    }

    #[test]
    fn leaves_a_single_column_whole() {
        assert_eq!(sniffed("note\nhello, world\nbye\n"), ';');
        assert_eq!(sniffed("id\n1\n2\n"), ',');
        assert_eq!(sniffed(""), ',');
    }

    #[test]
    fn ignores_a_row_cut_by_the_end_of_the_sample() {
        let fit = measure(b"a,b,c\n1,2,3\n1,2", false, b',');
        assert_eq!((fit.width, fit.agreement), (3, EVERY_ROW));
    }

    #[test]
    fn returns_the_whole_input_after_looking_at_its_start() {
        let text = "a;b\n".repeat(40_000);
        let (delimiter, mut input) = sniff_delimiter(text.as_bytes()).unwrap();
        let mut read = String::new();
        input.read_to_string(&mut read).unwrap();
        assert_eq!(delimiter, b';');
        assert_eq!(read, text);
    }
}
