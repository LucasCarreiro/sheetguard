# sheetguard

sheetguard checks a CSV or Parquet file against a written contract before the file reaches a database or a dashboard. It lists every broken rule with the line, the column, the value and the reason, and its exit status can stop a pipeline. Rules can look at one cell, at several columns of a row, at the whole file or at another file.

It can also compare a delivery with the one before it, because a file can meet its contract and still be wrong. Reports come as text, JSON, JUnit or HTML.

It is aimed at the exports that business systems really produce: semicolons, decimal commas, day-first dates, Windows-1252 text. It can also write the first version of the contract from a file you trust. Large files are split between processors: 10 million rows take 3 to 4 seconds on two of them.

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

Line 2 shows why the notation belongs in the contract. In a file that uses decimal commas, `12.34` is not a price: a loader that drops the dots as thousands separators stores 1234.

## Try it

Download the program from the [releases](https://github.com/LucasCarreiro/sheetguard/releases/latest), as a single file that needs nothing else. On Linux:

```console
curl -L https://github.com/LucasCarreiro/sheetguard/releases/latest/download/sheetguard-linux-x86_64.tar.gz | tar xz
./sheetguard-linux-x86_64/sheetguard --version
```

| File | For |
| --- | --- |
| `sheetguard-linux-x86_64.tar.gz`, `sheetguard-linux-aarch64.tar.gz` | Linux with glibc 2.34 or newer: Ubuntu 22.04, Debian 12, RHEL 9 and later |
| `sheetguard-macos-aarch64.tar.gz` | macOS on Apple silicon |
| `sheetguard-windows-x86_64.zip` | Windows |

To build it, you need Rust 1.88 or newer and a C compiler, which builds the Zstandard library used by Parquet files:

```console
git clone https://github.com/LucasCarreiro/sheetguard
cd sheetguard
cargo install --path .
sheetguard check --contract examples/sales.toml examples/sales_broken.csv
```

A file that meets the contract gets two lines:

```console
$ sheetguard check --contract examples/sales.toml examples/sales_ok.csv
PASS  examples/sales_ok.csv
      4 rows checked against examples/sales.toml
```

## Starting from a good file

`infer` reads a whole file and writes a contract for it. [examples/shipments.csv](examples/shipments.csv) starts like this:

```text
shipment;shipped_on;carrier;boxes;weight_kg;note
SH-4101;02/03/2026;rail;35;452,7;
SH-4102;02/03/2026;air;39;248,5;
SH-4103;03/03/2026;road;38;901,1;
SH-4104;03/03/2026;rail;1;125,3;
SH-4105;04/03/2026;air;31;1.726,8;Fragile
```

```console
$ sheetguard infer examples/shipments.csv
# Draft written from 24 rows. Review it before using it.
# Limits seen in the file are commented out: keep the ones that must always hold.

[file]
delimiter = ";"
decimal_separator = ","
thousands_separator = "."
null_values = ["-"]
final_newline = true

[[column]]
name = "shipment"
type = "text"
pattern = 'SH-\d{4}'
unique = true

[[column]]
name = "shipped_on"
type = "date"
format = "DD/MM/YYYY"
# min = 2026-03-02
# max = 2026-03-13

[[column]]
name = "carrier"
type = "text"
one_of = ["air", "rail", "road"]

[[column]]
name = "boxes"
type = "integer"
# min = 1
# max = 39

[[column]]
name = "weight_kg"
type = "decimal"
max_decimals = 1
# min = 69.0
# max = 1726.8

[[column]]
name = "note"
type = "text"
required = false # empty in 21 of 24 rows
# max_length = 17
```

Use `--output contract.toml` to save it. An existing file is never overwritten.

Only what is likely to hold tomorrow becomes a rule: types, notation, layouts, codes of a fixed shape, short lists whose values keep repeating, the first identifier that never repeats. Limits such as the largest weight are written as comments, because the next good file will probably pass them. The file always meets the contract written from it, with or without those comments.

When the file leaves room for doubt, the draft says so:

```toml
# Check the order: every value could also be MM/DD/YYYY.
# Check the separators: "1.250" was read as 1.250, but it could also be 1250.
```

Digits that look like a code stay as text: numbers with leading zeros, or ten digits or more in every row, as in a barcode. A file with a broken row or a misplaced quote is refused, since there is nothing safe to learn from it.

## Writing a contract

This is the contract used in the first example:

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

[[column]]
name = "store"
type = "integer"
min = 1
max = 40

[[column]]
name = "barcode"
type = "text"
pattern = '\d{13}'

[[column]]
name = "quantity"
type = "integer"
min = 1

[[column]]
name = "unit_price"
type = "decimal"
min = 0.01
max = 5000
max_decimals = 2

[[column]]
name = "channel"
type = "text"
one_of = ["store", "web", "phone"]

[[column]]
name = "note"
type = "text"
required = false
max_length = 40
```

A contract is strict until it says otherwise. Every column must exist and have a value in every row, the order is fixed, unknown columns are refused and a file without rows fails.

### `[file]`

| Option | Default | Meaning |
| --- | --- | --- |
| `delimiter` | `","` | One ASCII character |
| `encoding` | `"utf-8"` | `"utf-8"` or `"windows-1252"` |
| `decimal_separator` | `"."` | Used by integer and decimal columns |
| `thousands_separator` | none | When set, groups must have three digits; numbers without groups are accepted too |
| `null_values` | `[]` | Texts that mean "no value", besides blank cells |
| `column_order` | `"fixed"` | `"free"` accepts any order |
| `extra_columns` | `"reject"` | `"allow"` ignores columns that are not in the contract |
| `min_rows` | `1` | Fewest data rows accepted |
| `final_newline` | `false` | `true` refuses a CSV file that does not end with a line break, because it may have been cut |

### `[[column]]`

| Option | Applies to | Meaning |
| --- | --- | --- |
| `name` | all | Exact header text |
| `type` | all | `text`, `integer`, `decimal`, `date` or `datetime` |
| `required` | all | `true` by default; `false` accepts blank cells, but the column must still exist |
| `min`, `max` | numbers and dates | Inclusive limits; dates are written as TOML dates, such as `2026-01-31` |
| `max_decimals` | `decimal` | Most digits after the decimal separator, counting zeros |
| `format` | `date`, `datetime` | Built from `YYYY`, `MM`, `DD`, `hh`, `mm` and `ss` |
| `min_length`, `max_length` | `text` | In characters |
| `pattern` | `text` | Regular expression that must match the whole cell |
| `one_of` | `text` | List of accepted values |
| `unique` | all | `true` refuses a value that already appeared in the file |
| `compare` | all | `false` leaves the column out of `sheetguard compare` |
| `severity` | all | `"error"` by default; `"warning"` reports the problems of this column without failing the file |

A misspelled option, or one that does not fit the column type, is an error with its line in the contract.

## Damaged files

A transfer that stops halfway, a disk that fills up, a page with an error saved as `sales.csv`: many programs open what is left without complaint. sheetguard refuses these files and says what happened to them.

| What arrived | What the report says |
| --- | --- |
| A file cut in the middle of a row | `5 fields, the file ends here without a line break` |
| A file cut in the middle of the last value, with `final_newline = true` | `no line break at the end, the file may have been cut` |
| Space that was reserved on the disk and never written | `null bytes, as if part of the file had never been written`, with the line |
| Two files joined into one | `the header again, as if two files had been joined`, with the line |
| Rows without line breaks | `the header has 100,001 columns and the contract has 8, line breaks may be missing` |
| Another format with the wrong name | `the file is a ZIP archive, such as an Excel workbook (.xlsx)`; also old Excel, gzip, Zstandard, PDF, HTML, XML and JSON |
| Text in UTF-16, with or without a mark | `the file is UTF-16, the contract says UTF-8` |
| A Parquet file with a page that changed | `Page CRC checksum mismatch`, when the program that wrote the file saved checksums, as Spark does |

`infer` refuses them too, except the cut in the last value: to `infer`, that is a file that does not end with a line break. When the good file ends with one, `final_newline = true` goes into the contract.

A cut at the exact end of a row leaves a file with nothing wrong in it. `min_rows` and `compare` are the ways to notice it.

## Parquet

The same contract works for both formats. Parquet files are recognized by their content, whatever their name.

```console
$ sheetguard check --contract examples/stock.toml examples/stock.parquet
FAIL  examples/stock.parquet
      8 rows checked against examples/stock.toml, 6 errors found

columns
  barcode (column 3) holds whole numbers, the contract says text

sku (column 2)
  empty, but required: 1 cell
    row 8
  does not match [A-Z]{3}-\d{2}: 1 cell
    row 7  "tea-01"

units (column 5)
  out of range, expected at least 0: 1 cell
    row 6  "-3"

unit_cost (column 6)
  too many decimals, expected at most 2: 1 cell
    row 3  "33.599999999999994"  15 decimals

store, sku
  repeated, but must be unique together: 1 row
    row 5  "12", "TEA-01"  first seen in row 4
```

The barcodes were saved as numbers, so a leading zero is already lost. A column stored with another type is one problem, not one for each row, and nothing is converted to hide it. `33.599999999999994` is what 11.2 * 3 gives in floating point, and it breaks `max_decimals`.

| Contract type | Accepted from Parquet |
| --- | --- |
| `text` | Strings, enums, JSON; booleans, read as `true` and `false`; bytes, if they are UTF-8 |
| `integer` | Integers of any size, decimals without decimal places |
| `decimal` | Integers, decimals, floating point |
| `date` | Dates |
| `datetime` | Timestamps, including the old INT96 kind |

Options about notation (`delimiter`, `encoding`, separators, `format`, `final_newline`) describe text, so they have no effect here. Problems are located by row, counting from 1. Timestamps stored in UTC are compared as UTC. `max_decimals` ignores zeros at the end, which come from the type of the column and not from the value.

Nested columns, times of day and UUIDs cannot be described by a contract. `extra_columns = "allow"` lets a file have them.

## Rules beyond one cell

[examples/orders.toml](examples/orders.toml) declares its columns and then what must be true between them:

```toml
[[unique]]
columns = ["order_id", "item"]

[[reference]]
name = "stores"
columns = ["store"]
key = ["store_id"]
file = "stores.csv"
contract = "stores.toml"

[[rule]]
check = "delivered_on >= ordered_on"
message = "delivered before it was ordered"

[[rule]]
check = "abs(total - quantity * unit_price) <= 0.01"

[[rule]]
when = "status = 'returned'"
check = "reason is not empty"

[[rule]]
check = "delivered_on - ordered_on <= 30"
message = "took more than 30 days to arrive"
severity = "warning"
```

```console
$ sheetguard check --contract examples/orders.toml examples/orders.csv
FAIL  examples/orders.csv
      8 rows checked against examples/orders.toml, 5 errors and 1 warning found

store (column 3)
  not found in stores (store_id): 1 cell
    line 5  "99"

order_id, item
  repeated, but must be unique together: 1 row
    line 8  "SO-0001", "2"  first seen in line 3

delivered_on, ordered_on
  delivered before it was ordered: 1 row
    line 4  "2026-02-28", "2026-03-03"
  warning: took more than 30 days to arrive: 1 row
    line 7  "2026-04-20", "2026-03-05"

total, quantity, unit_price
  breaks the rule abs(total - quantity * unit_price) <= 0.01: 1 row
    line 9  "85.88", "12", "7.99"

reason, status
  breaks the rule reason is not empty when status = 'returned': 1 row
    line 6  "", "returned"
```

### `[[unique]]`

The listed columns, taken together, cannot repeat. Values are compared by what they mean: `7` and `7.0` are the same number. A row with an empty cell among them is left out, as in SQL.

### `[[reference]]`

Every value must exist in another file, such as a list of stores or products.

| Option | Meaning |
| --- | --- |
| `name` | Used in the report and on the command line |
| `columns` | Columns of the file being checked |
| `key` | Columns of the other file, in the same order; by default they have the same names |
| `contract` | Contract of the other file, found from the folder of this one |
| `file` | The other file, found from the folder of this contract; optional |
| `severity` | `"error"` or `"warning"` |

When the other file arrives under a new name every day, give it on the command line: `--reference stores=inbox/stores_today.csv`.

The other file has to meet its own contract. If it does not, nothing is checked and the exit status is 2, because half a list of stores would turn good rows into errors. Empty cells are not looked up.

### `[[rule]]`

| Option | Meaning |
| --- | --- |
| `check` | Condition that must hold in every row |
| `when` | Condition that says which rows the rule is about; optional |
| `message` | Text for the report; by default it shows the condition |
| `severity` | `"error"` or `"warning"` |

Conditions are made of:

- column names, between backticks when they are not a plain word: `` `unit price` ``;
- numbers (`0.5`), text (`'web'`), dates (`2026-01-31`, `2026-01-31T18:00:00`);
- `=`, `!=`, `<`, `<=`, `>`, `>=`, and `is empty` or `is not empty` after a column;
- `+`, `-`, `*` and `abs(...)` on numbers; a date minus a date gives days; `date(...)` drops the time of day;
- `and`, `or`, `not` and parentheses.

Types are checked when the contract is read, so comparing a date with a number is a mistake in the contract and not a surprise in the middle of a file.

A rule needs values to decide. When an empty cell leaves the condition undecided the row passes, as with `CHECK` in SQL; write `is not empty` if the value has to be there. When a cell could not be read, or a column is missing from the file, the rule stays silent, because that problem was already reported.

### Warnings

Warnings are listed but do not change the exit status. A file that only has warnings is marked `WARN`. With `--strict` they count as errors.

## Comparing two deliveries

A store that sent nothing, prices that arrived in cents, a column that is suddenly empty: each row still meets the contract. `compare` reads two deliveries of the same file and shows what changed between them. Both files below pass `check`.

```console
$ sheetguard compare --contract examples/receipts.toml examples/receipts_july_06.csv examples/receipts_july_13.csv
DRIFT  examples/receipts_july_13.csv
       compared with examples/receipts_july_06.csv by examples/receipts.toml, 4 changes found

store (column 3)
  no longer there: 1 value
    "4"  20.3% before, none now

unit_price (column 6)
  higher than before: 97.5% were below 27.7, 63.7% are now
    before  1.37 to 27.71, median 6.32, mean 9.4808, 36 different values
    now     1.37 to 2771, median 14.6, mean 358.7881, 70 different values

discount (column 7)
  empty more often: 61.9% of the cells before, 98.4% now

payment (column 8)
  not seen before: 1 value
    "app"  none before, 19.1% now
```

The first file is the one known to be right. The contract tells how to read both. Its rules are not checked and rows with a wrong number of fields are left out, so `compare` comes after `check` and does not replace it. One of the files can be CSV and the other Parquet.

| Compared | Reported when |
| --- | --- |
| Rows | Their number changed by 30% or more, or the rows are the same as before, in any order |
| Empty and unreadable cells | Their share of the column changed by 5 points or more |
| Values, in columns with up to 1,000 different ones | A value with 1% of the column or more disappeared or is new, or 10% of the values moved from some values to others |
| Size of numbers, length of texts | The share of values below some limit changed by 10 points or more |
| Dates | The period they cover doubled or halved, by a week or more |

Being large is not enough. Apart from the period of the dates, a change is reported only if chance would explain it less than once in a thousand times, so small files do not raise alarms for a few rows. Columns marked as `unique` are compared only by their empty and unreadable cells.

The limits, in percent, can be written in the contract:

```toml
[compare]
rows = 30
empty = 5
shift = 10
value = 1
same_rows = "reject"
```

These are the defaults. `same_rows = "allow"` is for files that may stay the same for days, such as a list of stores. In a `[[column]]`, `compare = false` leaves it out, which suits numbers that always grow. `check` ignores all of these.

## Reports

`--output` writes a report to a file and can be repeated. `--format` changes what is printed.

```console
sheetguard check --contract sales.toml --output report.xml --output report.html sales.csv
sheetguard check --contract sales.toml --format json sales.csv
```

| Extension | Format | For |
| --- | --- | --- |
| `.xml` | `junit` | CI services. Each column and rule of the contract is a test, with the same name every day |
| `.json` | `json` | Other programs |
| `.html` | `html` | People. One page, without scripts, that can be sent by e-mail |

[docs/reports.md](docs/reports.md) describes the fields. This is the HTML page of the comparison above:

![HTML report with four changes: a store that disappeared, higher prices, more empty discounts and a new form of payment](docs/comparison.png)

## Large files

A file is divided between all processors, and the report is the same with any number of them. Memory does not grow with the file.

| 10 million rows | Checks | Threads | Time | Peak memory |
| --- | --- | ---: | ---: | ---: |
| CSV, 661 MiB | 9 columns and one rule | 1 | 5.67 s | 18 MiB |
| CSV, 661 MiB | 9 columns and one rule | 2 | 3.32 s | 18 MiB |
| CSV, 661 MiB | the same and a unique column | 2 | 5.48 s | 277 MiB |
| CSV, 661 MiB | the same, with `--key-memory 32` | 2 | 5.56 s | 56 MiB |
| Parquet, 308 MiB | 9 columns and one rule | 2 | 2.72 s | 26 MiB |

These are the fastest of three runs on a virtual machine with two Intel Xeon processors at 2.30 GHz. [benchmark/run.py](benchmark/run.py) writes the same files and measures them on your machine, on Linux or macOS:

```console
python3 benchmark/run.py
```

Comparing the CSV with the Parquet file takes 8.45 s and 27 MiB with two threads. All the results, with 30 million rows too, are in [docs/benchmark.md](docs/benchmark.md).

`unique` has to remember every value it has seen. These values take up to 256 MiB, or what `--key-memory` says, and the rest goes to temporary files that are deleted at the end. `--threads N` sets the number of threads.

## Exit status

| Status | Meaning |
| --- | --- |
| 0 | Every file meets the contract, perhaps with warnings |
| 1 | At least one file breaks it |
| 2 | The contract, a file or a reference could not be used, a report could not be written, there was no room for temporary files or the program itself failed |

The status never depends on who reads the messages, and it is the same as the `status` in the JSON report. [docs/pipelines.md](docs/pipelines.md) shows how to use it in a script and in GitHub Actions.

`compare` ends with 0 when nothing important changed, 1 when something did and 2 when the files could not be compared. `infer` ends with 0 when it wrote a contract and 2 when it did not.

Several files can be checked in one run, and `-` reads CSV from standard input. `--samples N` sets how many failing lines are shown for each rule; the counts always cover the whole file.

## How it works

CSV is cut into blocks of 1 MiB that end where a row ends, even when cells contain line breaks. Parquet is cut into slices of 65,536 rows. Threads check these pieces and the partial results are merged in the order of the file. Only counters, a few samples and a 128-bit fingerprint for each key are kept. Numbers are compared and calculated as exact decimals, never as floating point. `compare` summarizes each column in the same pass: counts of values, a histogram of sizes, and a sum of row fingerprints that shows when the rows are the same. The reasoning behind these choices is in [docs/design.md](docs/design.md).

## Limitations

- The first non-blank line of a CSV file must be the header.
- Parquet cannot be read from standard input, because its index is at the end of the file.
- `infer` looks at one column at a time. Rules across columns and references are up to you.
- Conditions have no division and no rounding. Programs round in different ways, so a total is better checked with a tolerance, as in the example above.
- Uniqueness is checked inside each file, not across the files of one run.
- The keys of a `[[reference]]` have to fit in memory.
- `infer` uses one processor.
- `compare` looks at one column at a time and needs both files. It cannot keep a summary of the first one.
- In CSV, two-digit years, fractions of a second and time zones are not supported.
- A quote that is never closed ends the check at that point, because the rest of the file can no longer be split into rows safely.

## Development

```console
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Most of the behavior is tested with generated files and [proptest](https://crates.io/crates/proptest), which reduces a failure to the smallest file that still shows it:

- a good file passes in any notation, and mistakes placed in it are all reported, in the right line, with nothing else;
- with `final_newline`, a file cut at any byte inside a row never passes;
- after random damage there is always a verdict, the same with any number of threads, and the reports can be read by JSON and XML parsers;
- the CSV reader agrees with the `csv` crate, exact decimals with whole numbers and conditions with a direct evaluation;
- a file always meets the contract inferred from it, and the same data has the same verdict in CSV and in Parquet.

`PROPTEST_CASES=100000 cargo test --release --test properties` runs a longer search. The suite also checks that the output shown in this file and in the guide to the reports is what the program prints. The Parquet files in `tests/data` were written by PyArrow and DuckDB with [tests/data/write.py](tests/data/write.py).

A new version in `Cargo.toml` becomes a release when it reaches the main branch and every test passes. [release/package.py](release/package.py) builds, packs and tries the program on each system.

## License

MIT
