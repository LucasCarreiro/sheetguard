# sheetguard

[![tests](https://github.com/LucasCarreiro/sheetguard/actions/workflows/tests.yml/badge.svg?branch=main)](https://github.com/LucasCarreiro/sheetguard/actions/workflows/tests.yml)

sheetguard checks a CSV or Parquet file against a written contract before the file reaches a database or a dashboard. It lists every broken rule with the line, the column, the value and the reason, and its exit status can stop a pipeline.

```console
$ sheetguard check --contract examples/sales.toml examples/sales_broken.csv
FAIL  examples/sales_broken.csv
      8 rows checked against examples/sales.toml, 12 errors found

rows
  wrong number of fields, the header has 8: 1 row
    line 9  7 fields
  quotes in the wrong place: 1 row
    line 8  "Gift wrap"  column 8, note: text after the closing quote

order_id (column 1)
  does not match SO-\d{6}: 1 cell
    line 10  "106"

sold_on (column 2)
  not a date in DD/MM/YYYY: 2 cells
    line 3  "03/14/2026"  month 14 does not exist, day and month look swapped
    line 6  "30/02/2026"  day 30 does not exist in month 2 of 2026

store (column 3)
  empty, but required: 1 cell
    line 6

barcode (column 4)
  does not match \d{13}: 1 cell
    line 3  "7,89E+12"

quantity (column 5)
  out of range, expected at least 1: 1 cell
    line 4  "0"

unit_price (column 6)
  not a decimal number: 1 cell
    line 2  "12.34"  thousands separator in the wrong place
  too many decimals, expected at most 2: 1 cell
    line 7  "19,999"  3 decimals
  out of range, expected 0.01 to 5000: 1 cell
    line 10  "7.150,00"

channel (column 7)
  not one of store, web, phone: 1 cell
    line 7  "Web"
```

Line 2 is the reason to write the notation in the contract. In a file with decimal commas, `12.34` is not a price. [Frictionless](docs/design.md#existing-tools), told about the same separators, drops the dot and reads 1234 without an error.

## Try it

The program is a single file that needs nothing else. On Linux:

```console
curl -L https://github.com/LucasCarreiro/sheetguard/releases/latest/download/sheetguard-linux-x86_64.tar.gz | tar xz
cd sheetguard-linux-x86_64
./sheetguard check --contract examples/sales.toml examples/sales_broken.csv
```

The [releases](https://github.com/LucasCarreiro/sheetguard/releases/latest) also have programs for Linux on ARM, macOS on Apple silicon and Windows. On Linux they need glibc 2.34, which is in Ubuntu 22.04, Debian 12, RHEL 9 and later.

To build it, you need Rust 1.88 and a C compiler, for the Zstandard library that reads some Parquet files:

```console
cargo install --locked --git https://github.com/LucasCarreiro/sheetguard
```

## The contract

```toml
[file]
delimiter = ";"
decimal_separator = ","
thousands_separator = "."
null_values = ["NULL", "-"]

[[column]]
name = "order_id"
type = "text"
pattern = 'SO-\d{6}'

[[column]]
name = "sold_on"
type = "date"
format = "DD/MM/YYYY"
min = 2026-01-01
max = 2026-12-31
```

Columns have a type, limits, patterns, lists of values and `unique`. Rules can also compare the columns of a row, with exact decimals:

```toml
[[rule]]
check = "delivered_on >= ordered_on"
message = "delivered before it was ordered"

[[rule]]
check = "abs(total - quantity * unit_price) <= 0.01"
```

A `[[reference]]` looks for each value in another file, such as a list of stores. A contract is strict until it says otherwise, and `severity = "warning"` reports a problem without failing the file. [docs/contract.md](docs/contract.md) has every option.

The same contract checks CSV and Parquet. In Parquet, a barcode saved as a number is one problem of the column, and nothing is converted to hide it.

You do not have to start from an empty page. `sheetguard infer examples/shipments.csv` reads a whole file and [writes a contract](docs/contract.md#starting-from-a-good-file) for it, with a comment wherever the file is ambiguous.

## What a contract cannot see

A store that sent nothing, prices that arrived in cents, a column that is suddenly empty: each row still meets the contract. `compare` reads two deliveries and shows [what changed between them](docs/compare.md), when the change is large and chance does not explain it.

```console
sheetguard compare --contract examples/receipts.toml --output drift.html examples/receipts_july_06.csv examples/receipts_july_13.csv
```

![HTML report with four changes: a store that disappeared, higher prices, more empty discounts and a new form of payment](docs/comparison.png)

## In a pipeline

| Status | Meaning |
| --- | --- |
| 0 | Every file meets the contract, perhaps with warnings |
| 1 | At least one file breaks it |
| 2 | A file could not be checked, so nothing is known about it |

Reports come as text, JSON, [JUnit](docs/reports.md#junit) for CI services and HTML to send to whoever produced the file. A [damaged file](docs/contract.md#damaged-files), such as half a transfer, an Excel workbook renamed to `.csv` or two deliveries joined into one, is refused with the name of what happened to it. [docs/pipelines.md](docs/pipelines.md) has a script for a folder where files arrive and a job for GitHub Actions.

## How it works

CSV is cut into blocks of 1 MiB that end where a row ends, even when cells contain line breaks. Parquet is cut into slices of 65,536 rows. Threads check these pieces, and the results are merged in the order of the file, so the report is the same with any number of threads. Only counters, a few samples and a 128-bit fingerprint for each key are kept. Numbers are exact decimals, never floating point.

[docs/design.md](docs/design.md) has a map of the code, what is guaranteed and which test holds it, and the alternatives that were left out.

## Speed

A file is divided between all processors, and memory does not grow with the file.

| 10 million rows | Checks | Threads | Time | Peak memory |
| --- | --- | ---: | ---: | ---: |
| CSV, 661 MiB | 9 columns and one rule | 1 | 6.21 s | 18 MiB |
| CSV, 661 MiB | 9 columns and one rule | 2 | 3.08 s | 18 MiB |
| CSV, 661 MiB | the same and a unique column | 2 | 5.56 s | 277 MiB |
| CSV, 661 MiB | the same, with `--key-memory 32` | 2 | 6.45 s | 54 MiB |
| Parquet, 308 MiB | 9 columns and one rule | 2 | 2.87 s | 26 MiB |

Fastest of three runs on a virtual machine with two Intel Xeon processors at 2.10 GHz. `python3 benchmark/run.py` writes the same files and measures them on your machine. [docs/benchmark.md](docs/benchmark.md) has all the results, with 30 million rows and next to Frictionless, which took 30 times longer for almost the same checks on one thread.

## Limitations

- The first line of a CSV file that is not blank must be the header.
- Parquet cannot be read from standard input, because its index is at the end of the file.
- Conditions have no division and no rounding. Programs round in different ways, so a total is better checked with a tolerance.
- Uniqueness is checked inside each file, not across the files of one run, and the keys of a `[[reference]]` have to fit in memory.
- `compare` looks at one column at a time and needs both files.
- In CSV, two-digit years, fractions of a second and time zones are not supported.
- A quote that is never closed ends the check there, because the rest of the file can no longer be split into rows safely.

## Development

```console
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The tests also run the commands shown in this file and in `docs`, and compare what they print. `PROPTEST_CASES=100000 cargo test --release --test properties` searches for longer in the generated files.

## License

MIT
