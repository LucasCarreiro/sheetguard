use std::fs::File;
use std::io::{self, BufRead, BufReader, Seek, Write};

use super::table::Place;
use super::{Entry, KeyTable};

const PARTITION_BITS: u32 = 4;
const PARTITIONS: usize = 1 << PARTITION_BITS;
const BUFFER_BYTES: usize = 64 * 1024;

#[derive(Debug)]
pub struct UniqueKeys {
    memory: usize,
    level: u32,
    table: KeyTable,
    overflows: [Option<Overflow>; PARTITIONS],
}

impl UniqueKeys {
    pub fn new(memory: usize) -> Self {
        Self::at_level(memory, 0)
    }

    fn at_level(memory: usize, level: u32) -> Self {
        Self {
            memory,
            level,
            table: KeyTable::within(memory),
            overflows: Default::default(),
        }
    }

    pub fn first_position(&mut self, entry: &Entry) -> io::Result<Option<u64>> {
        match self.table.insert(entry.key, entry.position) {
            Place::New => Ok(None),
            Place::Taken { first } => Ok(Some(first)),
            Place::Full => {
                let bits = entry.key.check.wrapping_shr(self.level * PARTITION_BITS);
                let overflow = match &mut self.overflows[bits as usize % PARTITIONS] {
                    Some(overflow) => overflow,
                    none => none.insert(Overflow::create()?),
                };
                overflow.add(entry)?;
                Ok(None)
            }
        }
    }

    pub fn finish(self, repeated: &mut impl FnMut(&Entry, u64)) -> io::Result<()> {
        let Self {
            memory,
            level,
            table,
            overflows,
        } = self;
        drop(table);
        let mut entry = Entry::default();
        for overflow in overflows.into_iter().flatten() {
            let mut keys = Self::at_level(memory, level + 1);
            let mut log = overflow.into_log()?;
            while entry.read_from(&mut log).map_err(temporary)? {
                if let Some(first) = keys.first_position(&entry)? {
                    repeated(&entry, first);
                }
            }
            drop(log);
            keys.finish(repeated)?;
        }
        Ok(())
    }
}

#[derive(Debug)]
struct Overflow {
    file: File,
    pending: Vec<u8>,
}

impl Overflow {
    fn create() -> io::Result<Self> {
        Ok(Self {
            file: tempfile::tempfile().map_err(temporary)?,
            pending: Vec::with_capacity(BUFFER_BYTES),
        })
    }

    fn add(&mut self, entry: &Entry) -> io::Result<()> {
        entry.append_to(&mut self.pending);
        if self.pending.len() >= BUFFER_BYTES {
            self.file.write_all(&self.pending).map_err(temporary)?;
            self.pending.clear();
        }
        Ok(())
    }

    fn into_log(self) -> io::Result<impl BufRead> {
        let Self { mut file, pending } = self;
        file.write_all(&pending).map_err(temporary)?;
        file.rewind().map_err(temporary)?;
        Ok(BufReader::with_capacity(BUFFER_BYTES, file))
    }
}

fn temporary(error: io::Error) -> io::Error {
    io::Error::new(
        error.kind(),
        format!("could not keep the keys in a temporary file: {error}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Fingerprinter;
    use std::collections::HashMap;

    type Repeats = Vec<(u64, u64)>;

    fn repeats(keys: &[u64], memory: usize) -> (Repeats, usize) {
        let fingerprinter = Fingerprinter::default();
        let mut unique = UniqueKeys::new(memory);
        let mut found = Vec::new();
        let mut entry = Entry::default();
        for (key, position) in keys.iter().zip(1..) {
            entry.set(fingerprinter.read(&key.to_le_bytes()), position);
            entry.show(&position.to_string());
            let first = unique.first_position(&entry).unwrap();
            found.extend(first.map(|first| (position, first)));
        }
        let spilled = unique.overflows.iter().flatten().count();
        unique
            .finish(&mut |entry, first| {
                assert_eq!(entry.shown(), [entry.position.to_string()]);
                found.push((entry.position, first));
            })
            .unwrap();
        found.sort_unstable();
        (found, spilled)
    }

    #[test]
    fn finds_the_same_repeats_with_any_amount_of_memory() {
        let keys: Vec<u64> = (0..120_000_u64)
            .map(|row| row.wrapping_mul(row) % 80_021)
            .collect();
        let mut first_positions = HashMap::new();
        let expected: Repeats = keys
            .iter()
            .zip(1..)
            .filter_map(|(&key, position)| {
                let first = *first_positions.entry(key).or_insert(position);
                (first != position).then_some((position, first))
            })
            .collect();
        assert!(expected.len() > 50_000);
        for (memory, spilled) in [(0, PARTITIONS), (1 << 20, PARTITIONS), (1 << 24, 0)] {
            assert_eq!(repeats(&keys, memory), (expected.clone(), spilled));
        }
    }
}
