use std::io::{self, BufRead, Read};

use super::Fingerprint;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    pub key: Fingerprint,
    pub position: u64,
    shown: Vec<u8>,
}

impl Entry {
    pub fn set(&mut self, key: Fingerprint, position: u64) {
        self.key = key;
        self.position = position;
        self.shown.clear();
    }

    pub fn show(&mut self, value: &str) {
        self.shown.extend_from_slice(&length_of(value.as_bytes()));
        self.shown.extend_from_slice(value.as_bytes());
    }

    pub fn shown(&self) -> Vec<String> {
        let mut values = Vec::new();
        let mut rest = self.shown.as_slice();
        while let Some((length, tail)) = rest.split_first_chunk() {
            let length = u32::from_le_bytes(*length) as usize;
            let (value, tail) = tail.split_at(length.min(tail.len()));
            values.push(String::from_utf8_lossy(value).into_owned());
            rest = tail;
        }
        values
    }

    pub fn append_to(&self, log: &mut Vec<u8>) {
        for part in [self.key.index, self.key.check, self.position] {
            log.extend_from_slice(&part.to_le_bytes());
        }
        log.extend_from_slice(&length_of(&self.shown));
        log.extend_from_slice(&self.shown);
    }

    pub fn read_from(&mut self, log: &mut impl BufRead) -> io::Result<bool> {
        if log.fill_buf()?.is_empty() {
            return Ok(false);
        }
        let key = Fingerprint {
            index: read_u64(log)?,
            check: read_u64(log)?,
        };
        self.set(key, read_u64(log)?);
        let mut length = [0; 4];
        log.read_exact(&mut length)?;
        self.shown.resize(u32::from_le_bytes(length) as usize, 0);
        log.read_exact(&mut self.shown)?;
        Ok(true)
    }
}

fn length_of(bytes: &[u8]) -> [u8; 4] {
    u32::try_from(bytes.len()).unwrap_or(u32::MAX).to_le_bytes()
}

fn read_u64(log: &mut impl Read) -> io::Result<u64> {
    let mut bytes = [0; 8];
    log.read_exact(&mut bytes)?;
    Ok(u64::from_le_bytes(bytes))
}
