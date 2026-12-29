# Comparing two deliveries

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
