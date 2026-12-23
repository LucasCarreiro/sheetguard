# sheetguard

sheetguard checks a CSV file against a written contract before the file reaches a database or a dashboard. It lists every broken rule with the line, the column, the value and the reason, and its exit status can stop a pipeline.

It is aimed at the exports that business systems really produce: semicolons, decimal commas, day-first dates, Windows-1252 text.

```console
$ sheetguard check --contract examples/sales.toml examples/sales_broken.csv
FAIL  examples/sales_broken.csv
      8 rows checked against examples/sales.toml, 12 problems found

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

You need Rust 1.88 or newer.

```console
git clone https://github.com/LucasCarreiro/sheetguard
cd sheetguard
cargo run -- check --contract examples/sales.toml examples/sales_broken.csv
```

To install the command, run `cargo install --path .`.

A file that meets the contract gets two lines:

```console
$ sheetguard check --contract examples/sales.toml examples/sales_ok.csv
PASS  examples/sales_ok.csv
      4 rows checked against examples/sales.toml
```

## Writing a contract

This is the contract used above:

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

A misspelled option, or one that does not fit the column type, is an error with its line in the contract.

## Exit status

| Status | Meaning |
| --- | --- |
| 0 | Every file meets the contract |
| 1 | At least one file breaks it |
| 2 | The contract or a file could not be read |

Several files can be checked in one run, and `-` reads standard input. `--samples N` sets how many failing lines are shown for each rule; the counts always cover the whole file.

## How it works

Rows are read one at a time and only counters and a few samples are kept, so memory does not grow with the file. Numbers are compared as exact decimals, never as floating point. The reasoning behind these choices is in [docs/design.md](docs/design.md).

## Limitations

- CSV only, and the first non-blank line must be the header.
- Rules look at one cell at a time. There is no uniqueness check and no rule across columns or files yet.
- Two-digit years, fractions of a second and time zones are not supported.
- A quote that is never closed ends the check at that point, because the rest of the file can no longer be split into rows safely.

## Development

```console
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The test suite compares the CSV reader with the `csv` crate on generated documents and checks that the output shown in this file is what the program prints.

## License

MIT
