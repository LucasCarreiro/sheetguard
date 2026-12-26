use std::fs::File;
use std::io::{self, BufRead, BufReader, Cursor, Read};
use std::path::Path;

const PARQUET_MARK: &[u8] = b"PAR1";
const BUFFER_BYTES: usize = 64 * 1024;

#[derive(Debug)]
pub enum Input<R> {
    Csv(R),
    Parquet(File),
}

pub fn open(path: &Path) -> io::Result<Input<impl BufRead + Send + use<>>> {
    let mut file = File::open(path)?;
    let start = read_start(&mut file)?;
    if start != PARQUET_MARK {
        let rest = BufReader::with_capacity(BUFFER_BYTES, file);
        return Ok(Input::Csv(Cursor::new(start).chain(rest)));
    }
    if file.metadata()?.is_file() {
        Ok(Input::Parquet(file))
    } else {
        Err(parquet_needs_a_file())
    }
}

pub fn stream<R: BufRead + Send>(mut input: R) -> io::Result<Input<impl BufRead + Send>> {
    let start = read_start(&mut input)?;
    if start == PARQUET_MARK {
        return Err(parquet_needs_a_file());
    }
    Ok(Input::Csv(Cursor::new(start).chain(input)))
}

fn read_start(input: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut start = Vec::with_capacity(PARQUET_MARK.len());
    input
        .take(PARQUET_MARK.len() as u64)
        .read_to_end(&mut start)?;
    Ok(start)
}

fn parquet_needs_a_file() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "Parquet is read from the end, so it needs a file and not a stream",
    )
}
