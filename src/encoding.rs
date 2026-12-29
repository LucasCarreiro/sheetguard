use std::io::{self, BufRead, Cursor, Read};

use serde::Deserialize;

pub const UTF8_MARK: &[u8] = b"\xEF\xBB\xBF";

const WINDOWS_1252_HIGH: [Option<char>; 32] = [
    Some('\u{20AC}'),
    None,
    Some('\u{201A}'),
    Some('\u{0192}'),
    Some('\u{201E}'),
    Some('\u{2026}'),
    Some('\u{2020}'),
    Some('\u{2021}'),
    Some('\u{02C6}'),
    Some('\u{2030}'),
    Some('\u{0160}'),
    Some('\u{2039}'),
    Some('\u{0152}'),
    None,
    Some('\u{017D}'),
    None,
    None,
    Some('\u{2018}'),
    Some('\u{2019}'),
    Some('\u{201C}'),
    Some('\u{201D}'),
    Some('\u{2022}'),
    Some('\u{2013}'),
    Some('\u{2014}'),
    Some('\u{02DC}'),
    Some('\u{2122}'),
    Some('\u{0161}'),
    Some('\u{203A}'),
    Some('\u{0153}'),
    None,
    Some('\u{017E}'),
    Some('\u{0178}'),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
pub enum Encoding {
    #[default]
    #[serde(rename = "utf-8")]
    Utf8,
    #[serde(rename = "windows-1252")]
    Windows1252,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("byte 0x{byte:02X} is not valid {encoding}")]
pub struct DecodeError {
    byte: u8,
    encoding: Encoding,
}

impl std::fmt::Display for Encoding {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Utf8 => "UTF-8",
            Self::Windows1252 => "Windows-1252",
        })
    }
}

impl Encoding {
    pub fn decode<'a>(
        self,
        bytes: &'a [u8],
        scratch: &'a mut String,
    ) -> Result<&'a str, DecodeError> {
        let invalid = |byte| DecodeError {
            byte,
            encoding: self,
        };
        match self {
            Self::Utf8 => read_utf8(bytes),
            Self::Windows1252 => {
                scratch.clear();
                for &byte in bytes {
                    let decoded = match byte {
                        0x80..=0x9F => WINDOWS_1252_HIGH[usize::from(byte - 0x80)],
                        _ => Some(char::from(byte)),
                    };
                    scratch.push(decoded.ok_or_else(|| invalid(byte))?);
                }
                Ok(scratch)
            }
        }
    }
}

pub fn read_utf8(bytes: &[u8]) -> Result<&str, DecodeError> {
    std::str::from_utf8(bytes).map_err(|error| DecodeError {
        byte: bytes.get(error.valid_up_to()).copied().unwrap_or(0),
        encoding: Encoding::Utf8,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ByteOrderMark {
    Utf8,
    Utf16,
}

pub fn strip_byte_order_mark<R: BufRead + Send>(
    mut input: R,
) -> io::Result<(Option<ByteOrderMark>, impl BufRead + Send)> {
    let mut start = Vec::with_capacity(UTF8_MARK.len());
    input
        .by_ref()
        .take(UTF8_MARK.len() as u64)
        .read_to_end(&mut start)?;
    let (mark, length) = match start.as_slice() {
        UTF8_MARK => (Some(ByteOrderMark::Utf8), UTF8_MARK.len()),
        [0xFF, 0xFE, ..] | [0xFE, 0xFF, ..] => (Some(ByteOrderMark::Utf16), 2),
        [0, 1..=255, ..] | [1..=255, 0, ..] => (Some(ByteOrderMark::Utf16), 0),
        _ => (None, 0),
    };
    let rest = Cursor::new(start.split_off(length));
    Ok((mark, rest.chain(input)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_windows_1252_letters_and_symbols() {
        let mut scratch = String::new();
        let decoded = Encoding::Windows1252.decode(b"S\xE3o Jos\xE9 \x80 10", &mut scratch);
        assert_eq!(decoded, Ok("S\u{e3}o Jos\u{e9} \u{20ac} 10"));
    }

    #[test]
    fn names_the_first_byte_that_cannot_be_decoded() {
        let mut scratch = String::new();
        let error = Encoding::Utf8
            .decode(b"Pre\xE7o", &mut scratch)
            .unwrap_err();
        assert_eq!(error.to_string(), "byte 0xE7 is not valid UTF-8");
        let error = Encoding::Windows1252
            .decode(b"a\x81", &mut scratch)
            .unwrap_err();
        assert_eq!(error.to_string(), "byte 0x81 is not valid Windows-1252");
    }

    #[test]
    fn strips_a_mark_and_returns_everything_else_untouched() {
        let cases: [(&[u8], Option<ByteOrderMark>, &[u8]); 7] = [
            (b"\xEF\xBB\xBFid", Some(ByteOrderMark::Utf8), b"id"),
            (b"\xFF\xFEi\0", Some(ByteOrderMark::Utf16), b"i\0"),
            (b"i\0d\0", Some(ByteOrderMark::Utf16), b"i\0d\0"),
            (b"\0i\0d", Some(ByteOrderMark::Utf16), b"\0i\0d"),
            (b"id,name", None, b"id,name"),
            (b"i", None, b"i"),
            (b"", None, b""),
        ];
        for (input, expected_mark, expected_rest) in cases {
            let (mark, mut rest) = strip_byte_order_mark(input).unwrap();
            let mut bytes = Vec::new();
            rest.read_to_end(&mut bytes).unwrap();
            assert_eq!((mark, bytes.as_slice()), (expected_mark, expected_rest));
        }
    }
}
