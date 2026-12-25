# Changelog

## Unreleased

### Added

- `sheetguard check`: reads CSV files as a stream and lists every broken rule with line, column, value and reason.
- TOML contracts with text, integer, decimal, date and datetime columns, required values, ranges, lengths, patterns and allowed values.
- Declared delimiter, encoding (UTF-8 or Windows-1252), decimal and thousands separators, null markers and minimum row count.
- Header check that tells missing, renamed, repeated, unexpected and moved columns apart.
- `[[rule]]`: conditions across the columns of a row, with exact arithmetic, dates, `when` and a message. Types are checked when the contract is read.
- `unique` on a column and `[[unique]]` for combinations of columns, with the line where the value was first seen.
- `[[reference]]`: values that must exist in another file, which is checked against its own contract first. `--reference NAME=FILE` chooses the file.
- Parquet files are checked against the same contracts, with failures located by row. A column stored with another type is reported once.
- `sheetguard infer`: writes a first contract from a good CSV or Parquet file, with the limits it saw as comments and a note where the file is ambiguous.
- `severity = "warning"` on columns and rules, and `--strict` to treat warnings as errors.

### Changed

- The report section about missing, moved or unexpected columns is called `columns` instead of `header`.

### Fixed

- A number such as `0.500` is refused when `.` separates thousands. It was read as 500, but no grouped number starts with a zero.
- Fractions of a second in `min` and `max` of a `datetime` column were ignored.
