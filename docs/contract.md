# The contract

A contract is a TOML file that says how to read a delivery and what must be true in it. `sheetguard infer` can write the [first version](#starting-from-a-good-file) from a file you trust. The options are in [`[file]`](#file) and [`[[column]]`](#column), and [rules beyond one cell](#rules-beyond-one-cell) are about rows, keys and other files. [Parquet](#parquet) files have fewer options, and [damaged files](#damaged-files) are refused without any.

## An example

This is [examples/sales.toml](../examples/sales.toml), the contract of the first example in the [README](../README.md):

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

A file that meets the contract gets two lines:

```console
$ sheetguard check --contract examples/sales.toml examples/sales_ok.csv
PASS  examples/sales_ok.csv
      4 rows checked against examples/sales.toml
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
| `one_of` | `text` | List of accepted values. A list that changes often is better kept in a file, as a [`[[reference]]`](#reference) |
| `unique` | all | `true` refuses a value that already appeared in the file |
| `compare` | all | `false` leaves the column out of `sheetguard compare` |
| `severity` | all | `"error"` by default; `"warning"` reports the problems of this column without failing the file |

A misspelled option, or one that does not fit the column type, is an error with its line in the contract.

## Rules beyond one cell

[examples/orders.toml](../examples/orders.toml) declares its columns and then what must be true between them:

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

## Starting from a good file

`infer` reads a whole file and writes a contract for it. [examples/shipments.csv](../examples/shipments.csv) starts like this:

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
