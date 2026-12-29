use std::fs::File;
use std::io::{self, BufRead, BufReader, Cursor, Read};
use std::path::Path;

use crate::encoding::UTF8_MARK;

const PARQUET_MARK: &[u8] = b"PAR1";
const START_BYTES: u64 = 64;
const BUFFER_BYTES: usize = 64 * 1024;

#[derive(Debug)]
pub enum Input<R> {
    Csv(R),
    Parquet(File),
    Other(OtherFormat),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OtherFormat {
    #[error("is a ZIP archive, such as an Excel workbook (.xlsx)")]
    Zip,
    #[error("is an old Office document, such as an Excel workbook (.xls)")]
    OldOffice,
    #[error("is compressed with gzip")]
    Gzip,
    #[error("is compressed with Zstandard")]
    Zstandard,
    #[error("is a PDF document")]
    Pdf,
    #[error("is a web page")]
    Html,
    #[error("is an XML document")]
    Xml,
    #[error("is a JSON document")]
    Json,
    #[error("starts with null bytes, as if it had never been written")]
    NullBytes,
}

const OTHER_FORMATS: [(&[u8], OtherFormat); 11] = [
    (b"PK\x03\x04", OtherFormat::Zip),
    (b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1", OtherFormat::OldOffice),
    (b"\x1F\x8B", OtherFormat::Gzip),
    (b"\x28\xB5\x2F\xFD", OtherFormat::Zstandard),
    (b"%PDF-", OtherFormat::Pdf),
    (b"<!doctypehtml", OtherFormat::Html),
    (b"<html", OtherFormat::Html),
    (b"<?xml", OtherFormat::Xml),
    (b"{\"", OtherFormat::Json),
    (b"[{\"", OtherFormat::Json),
    (b"\0\0\0\0", OtherFormat::NullBytes),
];

impl OtherFormat {
    fn recognize(start: &[u8]) -> Option<Self> {
        let text: Vec<u8> = start
            .strip_prefix(UTF8_MARK)
            .unwrap_or(start)
            .iter()
            .filter(|byte| !byte.is_ascii_whitespace())
            .map(u8::to_ascii_lowercase)
            .collect();
        OTHER_FORMATS
            .into_iter()
            .find(|(mark, _)| start.starts_with(mark) || text.starts_with(mark))
            .map(|(_, format)| format)
    }
}

pub fn open(path: &Path) -> io::Result<Input<impl BufRead + Send + use<>>> {
    let mut file = File::open(path)?;
    let start = read_start(&mut file)?;
    if start.starts_with(PARQUET_MARK) {
        return if file.metadata()?.is_file() {
            Ok(Input::Parquet(file))
        } else {
            Err(parquet_needs_a_file())
        };
    }
    let rest = BufReader::with_capacity(BUFFER_BYTES, file);
    Ok(classify(start, rest))
}

pub fn stream<R: BufRead + Send>(mut input: R) -> io::Result<Input<impl BufRead + Send>> {
    let start = read_start(&mut input)?;
    if start.starts_with(PARQUET_MARK) {
        return Err(parquet_needs_a_file());
    }
    Ok(classify(start, input))
}

fn classify<R: BufRead + Send>(start: Vec<u8>, rest: R) -> Input<impl BufRead + Send> {
    match OtherFormat::recognize(&start) {
        Some(format) => Input::Other(format),
        None => Input::Csv(Cursor::new(start).chain(rest)),
    }
}

fn read_start(input: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut start = Vec::new();
    input.take(START_BYTES).read_to_end(&mut start)?;
    Ok(start)
}

fn parquet_needs_a_file() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "Parquet is read from the end, so it needs a file and not a stream",
    )
}
