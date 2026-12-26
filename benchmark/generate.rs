use std::error::Error;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::Parser;
use parquet::basic::Compression;
use parquet::data_type::{ByteArray, ByteArrayType, DataType, Int32Type, Int64Type};
use parquet::errors::ParquetError;
use parquet::file::properties::WriterProperties;
use parquet::file::writer::{SerializedFileWriter, SerializedRowGroupWriter};
use parquet::schema::parser::parse_message_type;

const ROWS_PER_GROUP: u64 = 100_000;
const ROWS_PER_MISTAKE: u64 = 250_000;
const NEW_YEAR_2026: i32 = 20_454;
const DAYS_IN_MONTH: [u32; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
const CHANNELS: [&str; 3] = ["store", "web", "phone"];
const NOTES: [&str; 3] = ["Gift wrap", "Deliver after 18:00", "Fragile; call first"];
const SCHEMA: &str = "message sales {
    required binary order_id (UTF8);
    required int32 sold_on (DATE);
    required int32 store;
    required binary barcode (UTF8);
    required int32 quantity;
    required int32 unit_price (DECIMAL(9,2));
    required int64 total (DECIMAL(18,2));
    required binary channel (UTF8);
    optional binary note (UTF8);
}";

#[derive(Debug, Parser)]
#[command(about = "Write a file of invented sales, always the same for the same number of rows")]
struct Args {
    #[arg(help = "Number of rows")]
    rows: u64,
    #[arg(help = "New file, ending in .csv or .parquet")]
    output: PathBuf,
}

struct Sale {
    order: u64,
    day: u32,
    store: i32,
    barcode: u64,
    quantity: i32,
    unit_price: i32,
    total: i64,
    channel: &'static str,
    note: Option<&'static str>,
}

impl Sale {
    fn at(row: u64) -> Self {
        let mut random = Random::new(row);
        let quantity = 1 + random.below(12) as i32;
        let unit_price = 99 + random.below(250_000) as i32;
        let mut sale = Self {
            order: row + 1,
            day: random.below(365) as u32,
            store: 1 + random.below(40) as i32,
            barcode: 7_890_000_000_000 + random.below(9_999_999_999),
            quantity,
            unit_price,
            total: i64::from(quantity) * i64::from(unit_price),
            channel: CHANNELS[random.below(3) as usize],
            note: NOTES.get(random.below(30) as usize).copied(),
        };
        if row % ROWS_PER_MISTAKE == ROWS_PER_MISTAKE - 1 {
            match row / ROWS_PER_MISTAKE % 4 {
                0 => sale.order -= ROWS_PER_MISTAKE / 2,
                1 => sale.total += 100,
                2 => sale.channel = "fax",
                _ => {
                    sale.quantity = 0;
                    sale.total = 0;
                }
            }
        }
        sale
    }

    fn order_id(&self) -> String {
        format!("SO-{:010}", self.order)
    }
}

struct Random(u64);

impl Random {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }

    fn below(&mut self, limit: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (mixed ^ (mixed >> 31)) % limit
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let Args { rows, output } = Args::parse();
    match output.extension().and_then(|extension| extension.to_str()) {
        Some("csv") => write_csv(rows, &output)?,
        Some("parquet") => write_parquet(rows, &output)?,
        _ => return Err("the output must end in .csv or .parquet".into()),
    }
    Ok(())
}

fn write_csv(rows: u64, output: &Path) -> io::Result<()> {
    let mut out = BufWriter::new(File::create_new(output)?);
    writeln!(
        out,
        "order_id;sold_on;store;barcode;quantity;unit_price;total;channel;note"
    )?;
    for sale in (0..rows).map(Sale::at) {
        write!(
            out,
            "{};{};{};{};{};{};{};{};",
            sale.order_id(),
            day_first(sale.day),
            sale.store,
            sale.barcode,
            sale.quantity,
            with_comma(sale.unit_price.into()),
            with_comma(sale.total),
            sale.channel
        )?;
        match sale.note {
            Some(note) if note.contains(';') => writeln!(out, "\"{note}\"")?,
            note => writeln!(out, "{}", note.unwrap_or_default())?,
        }
    }
    out.flush()
}

fn day_first(day: u32) -> String {
    let mut left = day;
    let mut month = 0;
    while left >= DAYS_IN_MONTH[month] {
        left -= DAYS_IN_MONTH[month];
        month += 1;
    }
    format!("{:02}/{:02}/2026", left + 1, month + 1)
}

fn with_comma(cents: i64) -> String {
    let (whole, cents) = (cents / 100, cents % 100);
    if whole >= 1_000 {
        format!("{}.{:03},{cents:02}", whole / 1_000, whole % 1_000)
    } else {
        format!("{whole},{cents:02}")
    }
}

fn write_parquet(rows: u64, output: &Path) -> Result<(), Box<dyn Error>> {
    let schema = Arc::new(parse_message_type(SCHEMA)?);
    let properties = WriterProperties::builder()
        .set_compression(Compression::SNAPPY)
        .build();
    let file = File::create_new(output)?;
    let mut writer = SerializedFileWriter::new(file, schema, Arc::new(properties))?;
    let mut start = 0;
    while start < rows {
        let end = rows.min(start + ROWS_PER_GROUP);
        let sales: Vec<Sale> = (start..end).map(Sale::at).collect();
        let mut group = writer.next_row_group()?;
        write_group(&mut group, &sales)?;
        group.close()?;
        start = end;
    }
    writer.close()?;
    Ok(())
}

fn write_group(
    group: &mut SerializedRowGroupWriter<'_, File>,
    sales: &[Sale],
) -> Result<(), ParquetError> {
    let text = |text: &str| Some(ByteArray::from(text));
    write_column::<ByteArrayType>(group, sales, |sale| text(&sale.order_id()))?;
    write_column::<Int32Type>(group, sales, |sale| Some(NEW_YEAR_2026 + sale.day as i32))?;
    write_column::<Int32Type>(group, sales, |sale| Some(sale.store))?;
    write_column::<ByteArrayType>(group, sales, |sale| text(&sale.barcode.to_string()))?;
    write_column::<Int32Type>(group, sales, |sale| Some(sale.quantity))?;
    write_column::<Int32Type>(group, sales, |sale| Some(sale.unit_price))?;
    write_column::<Int64Type>(group, sales, |sale| Some(sale.total))?;
    write_column::<ByteArrayType>(group, sales, |sale| text(sale.channel))?;
    write_column::<ByteArrayType>(group, sales, |sale| sale.note.and_then(text))
}

fn write_column<T: DataType>(
    group: &mut SerializedRowGroupWriter<'_, File>,
    sales: &[Sale],
    value: impl Fn(&Sale) -> Option<T::T>,
) -> Result<(), ParquetError> {
    let cells: Vec<Option<T::T>> = sales.iter().map(value).collect();
    let levels: Vec<i16> = cells.iter().map(|cell| cell.is_some().into()).collect();
    let values: Vec<T::T> = cells.into_iter().flatten().collect();
    let Some(mut column) = group.next_column()? else {
        return Err(ParquetError::General("no column left to write".to_owned()));
    };
    column
        .typed::<T>()
        .write_batch(&values, Some(&levels), None)?;
    column.close()
}
