use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::sync::{Arc, Mutex, PoisonError};

use bytes::Bytes;
use parquet::errors::ParquetError;
use parquet::file::reader::{ChunkReader, Length};

#[derive(Debug, Clone)]
pub struct SharedFile {
    file: Arc<Mutex<File>>,
    length: u64,
}

impl SharedFile {
    pub fn new(file: File) -> io::Result<Self> {
        Ok(Self {
            length: file.metadata()?.len(),
            file: Arc::new(Mutex::new(file)),
        })
    }

    fn at<T>(&self, start: u64, read: impl FnOnce(&mut File) -> io::Result<T>) -> io::Result<T> {
        let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        file.seek(SeekFrom::Start(start))?;
        read(&mut file)
    }
}

impl Length for SharedFile {
    fn len(&self) -> u64 {
        self.length
    }
}

impl ChunkReader for SharedFile {
    type T = BufReader<ReadAt>;

    fn get_read(&self, start: u64) -> Result<Self::T, ParquetError> {
        Ok(BufReader::new(ReadAt {
            file: self.clone(),
            offset: start,
        }))
    }

    fn get_bytes(&self, start: u64, length: usize) -> Result<Bytes, ParquetError> {
        let end = start.checked_add(length as u64);
        if end.is_none_or(|end| end > self.length) {
            return Err(ParquetError::EOF(format!(
                "{length} bytes expected at {start}, but the file has {}",
                self.length
            )));
        }
        let mut bytes = vec![0; length];
        self.at(start, |file| file.read_exact(&mut bytes))?;
        Ok(bytes.into())
    }
}

#[derive(Debug)]
pub struct ReadAt {
    file: SharedFile,
    offset: u64,
}

impl Read for ReadAt {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.file.at(self.offset, |file| file.read(buffer))?;
        self.offset += read as u64;
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::thread;

    #[test]
    fn readers_on_several_threads_do_not_move_each_other() {
        let content: Vec<u8> = (0..200_000_u32).flat_map(u32::to_le_bytes).collect();
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&content).unwrap();
        let shared = SharedFile::new(file).unwrap();
        thread::scope(|scope| {
            for start in [0, 1, 50_001, 799_000] {
                let (shared, content) = (&shared, &content);
                scope.spawn(move || {
                    for _ in 0..20 {
                        let mut read = Vec::new();
                        let mut reader = shared.get_read(start as u64).unwrap();
                        reader.read_to_end(&mut read).unwrap();
                        assert!(read == content[start..]);
                        let bytes = shared.get_bytes(start as u64, 1_000).unwrap();
                        assert!(bytes == content[start..start + 1_000]);
                    }
                });
            }
        });
        assert!(shared.get_bytes(799_001, 1_000).is_err());
        assert!(shared.get_bytes(u64::MAX, 1).is_err());
    }
}
