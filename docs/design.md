# Design

## The problem

A file arrives every morning from a system nobody on the receiving side controls. Some days a column was renamed, a price came with the wrong separator or half of the rows are missing. Loaders tend to accept such files and the damage shows up later as a strange number on a dashboard.

sheetguard sits between the arrival and the load. It answers one question, "is this the file we agreed on?", and when the answer is no it says enough for someone to fix the export without opening the file.

## Existing tools

| Tool | What it is | Why not just use it |
| --- | --- | --- |
| [csv-validator](https://digital-preservation.github.io/csv-validator) | Scala program with its own CSV Schema language, made for digital archives | Needs a Java runtime; the schema language is a grammar to learn |
| [CSV Blueprint](https://github.com/JBZoo/CSV-Blueprint) | PHP tool with YAML schemas and a very long list of rules | The number of rules is its strength; here the goal is a contract that fits on one screen |
| [qsv validate](https://github.com/jqnatividad/qsv) | Part of a large CSV toolkit, driven by JSON Schema | JSON Schema describes JSON values, and `1.249,90` or `31/12/2026` are not JSON numbers or dates |
| [datacontract-cli](https://pypi.org/project/datacontract-cli/) | Python tool for the Open Data Contract Standard, with many data sources | Broader scope: it covers whole platforms, this covers one file on disk |

What sheetguard tries to do differently:

1. **The notation is part of the contract.** Delimiter, encoding, decimal separator, thousands separator and date layout are declared, and a cell that does not follow them is a failure instead of a guess.
2. **Failures are explained by cause.** `12.34` in a decimal-comma file is "thousands separator in the wrong place", `7,89E+12` is "scientific notation", `03/14/2026` is "day and month look swapped".
3. **One mistake gives one message.** A renamed column, a moved column or a million identical bad cells are each reported once, with a count.

## Decisions

### A CSV reader of its own

The `csv` crate is excellent for reading data and deliberately forgiving. A checker needs what a forgiving reader hides:

- quotes in the wrong place (`"Gift" wrap`, `5" pipe`), which programs read in different ways;
- a quote that never closes, which turns the rest of the file into a single cell;
- the line where each cell starts, not only the line where the row starts, since a quoted cell can span lines.

The reader is a state machine that receives bytes and does no input or output itself. A thin wrapper feeds it from any buffered source. That split makes it easy to test with every chunk size, and leaves room for reading parts of a file in parallel.

To keep the custom code honest, the tests generate documents and compare the result with the `csv` crate, using buffers from 1 byte up.

A row may take at most 4 MiB. Without a limit, one stray quote in a large file would load all of it into memory. The check stops there and says where the quote was opened.

The general rule is to refuse what programs could read differently and accept what they read the same way. A quote in the middle of an unquoted cell looks harmless, and many readers keep it as text, but PostgreSQL's `COPY` treats it as the start of a quoted part and may swallow the rows that follow. It is reported.

### Exact decimals

Numbers are stored as a 128-bit integer and a scale, up to 38 digits. With floating point, a limit such as `max = 0.3` could refuse a valid value or accept an invalid one. Two numbers with different scales are compared by their whole parts first and then by their fractions, so the comparison cannot overflow.

`max_decimals` counts the digits as they were written, zeros included. With decimal commas, `10,500` is ten and a half written with three decimals. In a price column that is far more often ten thousand five hundred from a system that uses commas for thousands, so a limit of two decimals catches it.

Limits in the contract can be TOML numbers. TOML reads them as floating point, so anything beyond 15 digits must be written as a string.

### Dates with a fixed layout

The usual `strptime` functions accept `1/2/2026` for a pattern that asks for two digits. Here every part has a fixed width, so a change in the exporter is noticed the day it happens. Two-digit years are refused in the contract itself because the century would be a guess.

### Header problems

Columns are matched by exact name. When a name is missing, the leftover columns are searched for one that looks like it, ignoring case and punctuation and allowing one different letter for each four. The two are reported together as one problem.

To find columns out of order, the positions found in the file are compared with the order in the contract, and the longest run that is still in order is kept. Only the columns outside it are reported. Moving one column to the end is then one message, not one for every column that shifted.

If the header has none of the expected columns, the check tries the other common delimiters on the header before giving up. A file with commas instead of semicolons gets that explanation rather than a list of missing columns.

### A row with the wrong number of cells

It is reported once and its cells are skipped. After a missing or extra delimiter every following cell is in the wrong place, and checking them would only add noise.

### Conditions as a small typed language

Rules such as "delivered after it was ordered" or "the total matches quantity times price" could be a list of ready-made checks (`greater_than`, `product_of`, `required_if`). Each one would need its own options, and the first unusual rule would not fit. A condition written as text covers them all and reads like the sentence people use to describe the rule.

Embedding an existing language was the other alternative. SQL expressions or a scripting engine bring their own number types, and floating point would undo the exact decimals used everywhere else. The language here is small enough to describe in five lines and works in three steps:

1. **Parsing** turns the text into a tree. `(` can open a calculation or a condition, so the parser does not try to tell them apart and leaves it to the next step.
2. **Type checking** turns the tree into separate structures for numbers, dates, text and truth values. A date cannot end up where a number is expected because that value cannot be built. Mistakes are reported with their line in the contract and their position in the condition.
3. **Evaluation** runs once per row on cells that were already read, so nothing is parsed twice.

Some things were left out on purpose:

- **Division**, since most quotients have no exact decimal form.
- **Rounding**, since systems disagree on where 0.125 goes. `abs(total - quantity * unit_price) <= 0.01` says how much difference is acceptable.
- **Order between texts**, where `"10" < "9"` is true. It is nearly always a number or a date declared with the wrong type.
- **Dates compared with dates that have a time.** `packed <= due` would be false for anything packed during the day it was due. `date(packed) <= due` states the intention.

A result with more than 38 digits is reported as a failure of the rule. Letting the row pass would hide it.

A condition can have at most 256 words and symbols. This also limits how deep the parser and the evaluator can recurse.

### Empty and unreadable cells

An empty cell makes a comparison undecided, not false, and `and`, `or` and `not` follow the three-valued logic of SQL. A rule fails a row only when its condition is false, and `when` selects a row only when it is true. This is how `CHECK` constraints behave, so a rule can move between a contract and a table definition without changing its meaning.

A cell that could not be read, or that is empty but required, has already been reported. Every rule and key that depends on it skips the row, so one bad cell still gives one message.

### Keys as fingerprints

To find a repeated value, every key seen so far has to be remembered. Three ways were considered:

- **Keep the keys.** Exact, but the memory depends on the length of the text.
- **Read the file twice**, with a compact filter in the first pass. Impossible for standard input.
- **Keep a fingerprint of each key.** This is what sheetguard does.

A fingerprint is 128 bits, from two independent SipHash functions with random seeds. Two different keys with the same fingerprint would be reported as a repetition that does not exist. With a billion distinct keys the chance of that happening anywhere in the file is below 1 in 10^20, and the random seeds prevent anyone from preparing a file that causes it. In exchange, each key takes the same space whatever its length, plus the line where it first appeared.

Before hashing, a key is written in a form that depends only on its meaning. `7`, `7.0` and `+07` give the same bytes, and each text is preceded by its length so that `ab, c` and `a, bc` stay different.

### The other file must be sound

A reference is only as good as the file behind it. If a row of the list of stores is unreadable, every sale of that store would be reported as wrong, and the person who gets the report would look for the problem in the wrong file. So the other file is checked against its own contract, and any error there stops the run with status 2. Warnings do not.

The types of both keys are compared before reading anything. Text `"007"` and number `7` never match, and a report full of missing values would be a poor way to say so.

References inside the contract of the other file are not followed. Cycles are therefore harmless, and a file can refer to itself, as in a list of employees with their managers.

### Severity

A warning is listed but does not change the exit status. `severity` belongs to a whole column instead of each of its options. Mixing both in one column usually means a second, softer limit, and a `[[rule]]` covers that: `min = 1` stays an error in the column and `check = "quantity <= 1000"` is a warning in a rule. Problems of structure, such as a missing column or a row of the wrong width, are always errors because the rest of the check depends on them.

`--strict` turns warnings into errors before counting, so the report and the exit status cannot disagree.

### Bounded memory

Failures are grouped by column and rule. Each group keeps a counter and the first few samples, cut at 200 characters, so a file where every row is wrong takes the same memory as a valid one. The reason of a failure is turned into text only for the samples that are kept.

Keys are the exception. Memory grows with the number of distinct keys, not with the size of the file.

### Contract format

TOML has native dates, literal strings that suit regular expressions, and an unambiguous syntax. YAML was the alternative and was dropped for its implicit conversions: many parsers read an unquoted `NO` as false, which is a bad surprise in a list of accepted country codes.

Options that do not fit the type of a column are refused with the line where they appear. A rule that is silently ignored is worse than no rule.

### Exit status

A file that breaks the contract (1) and a check that could not run or had no sound reference (2) are different problems for whoever is on call, so a scheduler can tell them apart. A read error in the middle of a file is never reported as a verdict.

## Not covered yet

- Parquet
- Writing a contract from a known good file
- Machine-readable output
