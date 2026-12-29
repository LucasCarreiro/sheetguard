# Changelog

## 0.1.1 - 2026-12-29

- Letters that cannot be seen, such as a zero-width space or a no-break space, are written by their number in the text, JUnit and HTML reports: `web\u{200b}`. Before, a refused value could look the same as an accepted one. Letters that change the direction of the text and control characters in the name of a file are written in the same way.
- Two joined files are recognized when both start with the byte order mark that Excel writes in UTF-8. `check` reported every column of the second header, and `infer` wrote a contract where everything was text.
- `check` refuses `-` given twice. The second one was reported as an empty file.
- A cell with misplaced quotes is shown in the encoding of the contract.
- A long `one_of` shows its first 20 values and how many were left out. It is also faster to check: with 400 values, 3 million rows went from 1.3 s to 0.5 s.
- The packages of a release have the examples and the guides.
- The reference of the contract and of `compare` left the README for `docs/contract.md` and `docs/compare.md`.

## 0.1.0 - 2026-12-28

First release.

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
- Files are checked by all processors, or by the number given in `--threads`. The report is always the same.
- `--key-memory` limits the memory used by `unique`. Values beyond it go to temporary files.
- A benchmark that writes its own data: `benchmark/run.py`.
- Reports in JSON, JUnit and HTML, printed with `--format` or written to files with `--output`.
- `sheetguard compare`: what changed between two deliveries of the same file, such as values that disappeared, a different distribution, more empty cells or the same rows sent twice. A change must be large and unlikely by chance.
- `[compare]` in the contract, with the limits of a normal change, and `compare = false` for a column.
- Damaged deliveries are recognized: files in another format (Excel, gzip, PDF, HTML, JSON), null bytes, two files joined into one, rows without line breaks and the place where a file was cut.
- `final_newline` in the contract refuses a file that does not end with a line break. `infer` writes it when the good file ends with one.
- Checksums of Parquet pages are verified when the file has them.
- Programs for Linux, macOS and Windows, with checksums and a signed statement of where they were built.
