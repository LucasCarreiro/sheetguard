# Design

## The problem

A file arrives every morning from a system nobody on the receiving side controls. Some days a column was renamed, a price came with the wrong separator or half of the rows are missing. Loaders tend to accept such files and the damage shows up later as a strange number on a dashboard.

sheetguard sits between the arrival and the load. It answers one question, "is this the file we agreed on?", and when the answer is no it says enough for someone to fix the export without opening the file.

## Existing tools

| Tool | What it is | Why not just use it |
| --- | --- | --- |
| [Frictionless](https://github.com/frictionlessdata/frictionless-py) | Python framework around [Table Schema](https://specs.frictionlessdata.io/table-schema/), for many formats and sources | The closest one. It knows about decimal and thousands separators, and forgives them |
| [csv-validator](https://digital-preservation.github.io/csv-validator) | Scala program with its own CSV Schema language, made for digital archives | Needs a Java runtime; the schema language is a grammar to learn |
| [CSV Blueprint](https://github.com/JBZoo/CSV-Blueprint) | PHP tool with YAML schemas and a very long list of rules | The number of rules is its strength; here the goal is a contract that fits on one screen |
| [qsv validate](https://github.com/jqnatividad/qsv) | Part of a large CSV toolkit, driven by JSON Schema | JSON Schema describes JSON values, and `1.249,90` or `31/12/2026` are not JSON numbers or dates |
| [datacontract-cli](https://pypi.org/project/datacontract-cli/) | Python tool for the Open Data Contract Standard, with many data sources | Broader scope: it covers whole platforms, this covers one file on disk |

Frictionless reads a number by removing the thousands separator wherever it is:

```pycon
>>> from frictionless import Field
>>> price = {"name": "price", "type": "number", "decimalChar": ",", "groupChar": "."}
>>> Field.from_descriptor(price).read_cell("12.34")
(Decimal('1234'), None)
```

That is version 5.21.0. With the contract of `examples/sales.toml` written as a schema, it finds nothing wrong in line 2 of [examples/sales_broken.csv](../examples/sales_broken.csv) or in the quotes of line 8. Being a Python library with many formats has a price too: [the same checks](benchmark.md#next-to-frictionless) take about 30 times longer.

What sheetguard tries to do differently:

1. **The notation is part of the contract.** Delimiter, encoding, decimal separator, thousands separator and date layout are declared, and a cell that does not follow them is a failure instead of a guess.
2. **Failures are explained by cause.** `12.34` in a decimal-comma file is "thousands separator in the wrong place", `7,89E+12` is "scientific notation", `03/14/2026` is "day and month look swapped".
3. **One mistake gives one message.** A renamed column, a moved column or a million identical bad cells are each reported once, with a count.

## Map of the code

```mermaid
flowchart TB
    csv[CSV file or standard input] --> blocks[Blocks of 1 MiB<br>that end where a row ends]
    parquet[Parquet file] --> slices[Slices of 65,536 rows]
    blocks --> checkers
    slices --> checkers
    contract[Contract in TOML] --> plan[Plan<br>columns found in the header,<br>rules to apply]
    plan --> checkers[One checker for each thread<br>cell, value, rules]
    checkers --> merger[Merger<br>in the order of the file]
    keys[(Keys of unique<br>columns, in memory<br>and then on disk)] <--> merger
    merger --> report[Report]
    report --> text & json[JSON] & junit[JUnit] & html[HTML]
```

| Where | What it does |
| --- | --- |
| `src/cli` | Arguments, one file for each command, report files and the exit status |
| `src/input.rs` | Tells CSV, Parquet and other formats apart by the first bytes |
| `src/csv.rs`, `src/csv` | The CSV reader and the search for places to cut a file |
| `src/table.rs`, `src/table` | Parquet: stored types, cells and one file shared by several threads |
| `src/contract.rs`, `src/contract` | The contract and the mistakes it can have, each with its line |
| `src/syntax.rs`, `src/condition.rs` | The language of the conditions: parser, types and evaluation |
| `src/number.rs`, `src/date.rs` | Exact decimals and dates with a fixed layout |
| `src/check.rs`, `src/check` | One module for each format, the checker of a row, the threads and the merger |
| `src/keys.rs`, `src/keys` | Fingerprints, the table of keys and the temporary files |
| `src/infer.rs`, `src/infer` | The first contract, from what was seen in a good file |
| `src/profile.rs`, `src/compare.rs` | A summary of each column and the difference between two of them |
| `src/output.rs`, `src/output` | One list of problems and a module for each format |

The library never opens a file named in a contract and never prints. `src/cli` does both, which lets the tests run whole checks on bytes in memory.

## What can be relied on

Each of these is a property, tested with generated files.

| Promise | Test |
| --- | --- |
| Every mistake is reported in its line, and nothing else is | `finds_every_defect_and_nothing_else` in [tests/properties.rs](../tests/properties.rs) |
| With `final_newline`, a file cut inside a row never passes | `a_file_cut_inside_a_row_never_passes` in the same file |
| Any damage ends in a verdict, and the reports can be read | `any_damage_gives_a_verdict_and_reports_that_can_be_read` in the same file |
| The number of threads and the size of the blocks do not change a report | `the_report_does_not_depend_on_how_the_work_is_divided` in [src/check/tests.rs](../src/check/tests.rs) |
| The same repeated keys are found with any amount of memory | `finds_the_same_repeats_with_any_amount_of_memory` in [src/keys/unique.rs](../src/keys/unique.rs) |
| The same data has the same verdict in CSV and in Parquet | `gives_the_same_verdict_for_the_same_data_in_both_formats` in [tests/parquet.rs](../tests/parquet.rs) |
| A file meets the contract written from it | `a_file_always_meets_the_contract_written_from_it` in [tests/infer.rs](../tests/infer.rs) |
| Two files from the same source are rarely a change | `chance_alone_is_rarely_a_change` in [tests/compare.rs](../tests/compare.rs) |

That memory does not grow with the file is measured in [benchmark.md](benchmark.md). [tests/exit_status.rs](../tests/exit_status.rs) goes through the ways a run can end without a check, and all of them must give 2.

## Reading a file

### A CSV reader of its own

The `csv` crate is excellent for reading data and deliberately forgiving. A checker needs what a forgiving reader hides:

- quotes in the wrong place (`"Gift" wrap`, `5" pipe`), which programs read in different ways;
- a quote that never closes, which turns the rest of the file into a single cell;
- the line where each cell starts, not only the line where the row starts, since a quoted cell can span lines.

The reader is a state machine that receives bytes and does no input or output itself. A thin wrapper feeds it from any buffered source. That split makes it easy to test with every buffer size, and lets several threads read parts of a file at the same time.

To keep the custom code honest, the tests generate documents and compare the result with the `csv` crate, using buffers from 1 byte up.

A row may take at most 4 MiB. Without a limit, one stray quote in a large file would load all of it into memory. The check stops there and says where the quote was opened. The limit is applied at the exact byte, so the message does not depend on the size of the buffers.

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

A file that lost its line breaks is one row, and its header has every value of the file. The first version looked for each name in the whole list and took more than a minute on a header of 3 MB, then listed each value as an unexpected column. Names are now found in one pass, and a header with a thousand columns more than the contract stops the check with one message.

### A row with the wrong number of cells

It is reported once and its cells are skipped. After a missing or extra delimiter every following cell is in the wrong place, and checking them would only add noise.

### Damage has a name

The files that fail most badly are not wrong tables. They are half a table, or no table at all. The first versions refused most of them with a true and useless message: a gzip file had "none of the columns in the contract".

Three kinds of damage are looked for:

- **Another format.** The first bytes tell a ZIP archive, a gzip file or a web page from a table. Only marks that no header could have are used.
- **Null bytes**, which are left when space is reserved for a file and the writing stops. They are a problem of the row and not of its cells. PostgreSQL refuses them in text and other programs end the text there, so a column of free text cannot let them through.
- **The header again** in the middle of the file, when two deliveries were joined. It would otherwise give one failure for each column that is not text. With a single column it is not reported, because `word` can be a word in a list of words. Excel starts every CSV in UTF-8 with an invisible mark, so the second header of such a file is not equal to the first until the mark is set aside.

The worst damage is the one that leaves a valid file. When a transfer stops inside the last cell, `web` becomes `we`, or 1250 becomes 12. The only trace is the missing line break at the end. Many programs never write one, so this cannot be a rule for everyone. It is `final_newline` in the contract, and `infer` turns it on when the good file has it, because it is a habit of the exporter like the delimiter. A test cuts good files at every kind of position and expects a failure unless the cut falls exactly between two rows.

Parquet can carry a checksum for each page, and the library ignores it unless a feature is turned on. Without it, a changed bit in a column of numbers is just another number. It is now on. On 10 million rows it costs about 2%, less than the difference between two runs.

## Two formats, one set of rules

### One set of rules, two file formats

The checks do not know where a row came from. Each format has a small module that opens the file, matches the columns and turns every cell into a value (text, exact number, date) or into the reason why it has none. From there on, ranges, patterns, conditions, keys and the report are the same code. A test writes the same random rows as CSV and as Parquet and expects the same failures in the same places.

The alternative was to turn Parquet values into text and send them through the CSV path. It would need less code, but it would hide what matters most in a typed file: that a barcode was saved as a number, or a date as text.

### Stored types

A Parquet column has one type for the whole file, so a wrong type is a problem of the column. It is reported once, with the type that was found, and its cells are left alone.

Which stored types satisfy which contract types is a decision, not a fact:

- **Integers do not satisfy `text`.** A code saved as a number has lost its leading zeros.
- **Floating point does not satisfy `integer`**, even when every value is whole. Whatever loads the file will see the stored type.
- **Decimals without decimal places satisfy `integer`**, since some databases export every integer that way.
- **Timestamps do not satisfy `date`.** pandas writes dates as timestamps at midnight, and it is better to learn that here than from a join that finds nothing.
- **A column with no type**, which some programs write when every value is missing, satisfies anything. `required` already decides if that is acceptable.

Floating point numbers are read through their shortest decimal form, the one that gives the same bits back. 19.99 is then exactly 19.99, and the result of 11.2 * 3 shows all of its noise.

### The Parquet library

Parquet has several compression codecs and encodings, and writing a reader would be a project of its own. The [`parquet`](https://crates.io/crates/parquet) crate from the Arrow project does that work, used here without Arrow itself. Columns are read in batches of 1,024 rows, so memory does not grow with the size of the file.

Damaged files are expected input for a checker, and random changes to valid files showed that the library sometimes panics on them, in 12 of 7,000 cases. Reading and decoding are wrapped so that a panic becomes a failed file with an explanation. The checks run outside the wrapper, which would otherwise hide their own mistakes.

The library prints a panic before anyone can catch it, so the message of a problem already explained used to appear next to the report. The wrapper now leaves a mark that the program reads before printing.

## Rules

### Contract format

TOML has native dates, literal strings that suit regular expressions, and an unambiguous syntax. YAML was the alternative and was dropped for its implicit conversions: many parsers read an unquoted `NO` as false, which is a bad surprise in a list of accepted country codes.

Options that do not fit the type of a column are refused with the line where they appear. A rule that is silently ignored is worse than no rule.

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

A fingerprint is 128 bits, from two independent SipHash functions with random seeds. Two different keys with the same fingerprint would be reported as a repetition that does not exist. With a billion distinct keys the chance of that happening anywhere in the file is below 1 in 10^20, and the random seeds prevent anyone from preparing a file that causes it. In exchange, each key takes 24 bytes whatever its length: the fingerprint and the line where it first appeared.

Before hashing, a key is written in a form that depends only on its meaning. `7`, `7.0` and `+07` give the same bytes, and each text is preceded by its length so that `ab, c` and `a, bc` stay different.

### The other file must be sound

A reference is only as good as the file behind it. If a row of the list of stores is unreadable, every sale of that store would be reported as wrong, and the person who gets the report would look for the problem in the wrong file. So the other file is checked against its own contract, and any error there stops the run with status 2. Warnings do not.

The types of both keys are compared before reading anything. Text `"007"` and number `7` never match, and a report full of missing values would be a poor way to say so.

References inside the contract of the other file are not followed. Cycles are therefore harmless, and a file can refer to itself, as in a list of employees with their managers.

### Severity

A warning is listed but does not change the exit status. `severity` belongs to a whole column instead of each of its options. Mixing both in one column usually means a second, softer limit, and a `[[rule]]` covers that: `min = 1` stays an error in the column and `check = "quantity <= 1000"` is a warning in a rule. Problems of structure, such as a missing column or a row of the wrong width, are always errors because the rest of the check depends on them.

`--strict` turns warnings into errors before counting, so the report and the exit status cannot disagree.

### Writing the first contract

Most tools that guess the types of a CSV file look at a sample. DuckDB, for example, reads [20,480 rows by default](https://duckdb.org/docs/2.0/data/csv/auto_detection). That suits a query, where a wrong guess fails right away. A contract is used for months, so `infer` reads every row.

One pass is enough. Each column starts with every number format and every date layout as candidates, and each cell removes the ones that cannot read it. When the file ends, the columns are compared to settle what a single one cannot: the number format is the one that reads the most columns, and a date such as 05/03/2026 follows another column where the order is certain.

What is still ambiguous gets a default and a comment in the draft. Choosing in silence would put a guess in a document people trust.

What becomes a rule depends on whether it should hold tomorrow:

- Types, notation, required cells and a constant number of decimals are properties of the exporter. They become rules.
- A list of accepted values is written only when there are at most 20 and each appears five times or more. If some value shows up only once, others probably exist that did not show up at all.
- A pattern is written when every value has the same length and the same kind of character in each position, and at least three values differ.
- Only the first column that could identify a row is marked as unique, and only from 20 rows on. In a small file many columns have no repetition by accident.
- The smallest and largest values describe one day. They are written as comments, ready to be turned into rules.

The file must meet the contract written from it. This is tested with random files, also after turning every comment with a limit into a rule. The first version failed that test for a column of 13-digit codes with a `None` among them.

## Speed and memory

### Checking a CSV file in parallel

The difficulty is cutting the file. A line break ends a row only when it is outside quotes, and whether a point of the file is inside quotes depends on everything before it. Three ways were considered:

- **Cut at any line break.** Wrong as soon as a cell has two lines.
- **Guess.** Each thread assumes a state for the start of its part, and the parts that guessed wrong are read again. [Ge and others](https://www.microsoft.com/en-us/research/publication/speculative-distributed-csv-data-parsing-for-big-data-analytics/) describe this for clusters.
- **Look for the cuts in sequence, quickly.** This is what sheetguard does.

Whichever thread is free takes the input, reads 1 MiB and finds the last row that ends in it. To do that it jumps from quote to quote and never looks at delimiters or values. The rest of the block goes to the next thread. The line breaks are counted in the same step, so each thread knows the line where its block starts.

On 3 million rows of the benchmark file this step took 45 ms of a check of 2.2 s. When every cell is quoted it took 550 ms of 2.8 s, because there is a quote to visit every few bytes. That part cannot be divided, so such a file will never be checked more than about 5 times faster than with one thread. Guessing would remove this ceiling and would need a second code path that is hard to test. It may be worth it on a machine with many processors.

The rules that decide what a quote means are now written twice, in the reader and in the search for cuts. A test cuts thousands of random documents, many of them broken, into blocks from 1 byte up and expects the same rows, lines and errors as reading them at once.

### The same report with any number of threads

A report that changed with the number of processors would be hard to trust and impossible to compare. Each block produces a partial result, with its counters, its first samples and the keys it saw. Partial results are merged in the order of the file, and samples and "first seen in line 2" come out as they would with one thread.

A thread that finishes early leaves its result in a queue and takes the next block. At most one result for each thread can wait there. If one block is slow, the others stop after a few blocks instead of filling the memory.

Each thread has its own copy of the rules of the columns. Sharing them was correct but slow: a compiled regular expression keeps working memory that only one thread can use at a time. Two threads needed 1.5 s for a file that takes 1.0 s with separate copies.

### Checking a Parquet file in parallel

A row group is the natural unit, but its size is up to whoever wrote the file, and many files have only one. The unit here is a slice of up to 65,536 rows of a row group. To reach its first row, a thread skips whole pages by reading their headers, without decompressing them.

The Parquet library reads files through clones of a file handle, and clones share one position in the file. Two threads would move each other. A small type keeps one handle behind a lock and moves it before each read. Decompression and decoding, which take most of the time, happen outside the lock.

### More keys than memory

`unique` remembers every value of a column. The first version used the hash map of the standard library, which doubles its table when it fills up. On 20 million distinct values it took 1.3 GiB. A limit on the number of keys was not enough either: the tables left behind by each doubling were holes that the allocator could not reuse, and a limit of 256 MiB became a peak of 327.

It was replaced by [extendible hashing](https://en.wikipedia.org/wiki/Extendible_hashing): the table is a list of segments of 48 KiB and a full segment is split in two. Growing costs one segment, nothing else moves, and the limit is a number of segments. The full segment is emptied and used again instead of being freed. Memory freed by one thread is not always available to the others, and with four threads that alone took the peak from 304 to 438 MiB.

When the limit is reached, segments that still have room go on receiving keys. A key that belongs to a full segment is written to one of 16 temporary files, chosen by other bits of its fingerprint. After the last row the table is dropped and each file is read back into a new one. If a file has too many keys for that, it is divided again in the same way.

The result is exact for two reasons. A segment that filled up never has room again, so a key is either in the table or in a file and never in both. And equal keys go to the same file in the order they were read, so the first one found is the first one in the original file.

By then the rows are long gone, so each key travels with the text that the report would show. This makes the files larger, 45 bytes for each order number of the benchmark. The alternative was a second look at the original file, which standard input does not allow.

The limit is about the tables. Buffers and partial results add about 10 MiB for each thread. The keys of a `[[reference]]` stay in memory without a limit, since lists of stores or products are usually much smaller than the file being checked.

Merging keys is done by one thread at a time, and it is the other step that limits the speed on machines with many processors: 160 to 200 ns for each key in the 3 million row file, where the rest of the work on a row takes about 860 ns.

### Bounded memory

Each thread holds one block of CSV, and Parquet columns are decoded 1,024 rows at a time. Failures are grouped by column and rule. Each group keeps a counter and the first few samples, cut at 200 characters, so a file where every row is wrong takes the same memory as a valid one. The reason of a failure is turned into text only for the samples that are kept.

Keys are the exception, up to the limit described above. `infer` uses the same table while it looks for a column that never repeats, and forgets the keys of a column at its first repetition.

## Reports

### One list of problems for every format

Text, JSON, JUnit and HTML could each walk through the result of a check and describe it. They would soon disagree about what counts as a problem. Instead, the result is first turned into one list, where a missing column, a file that ends early and a value out of range have the same shape: a rule, the columns, a message, a count and samples. Each format only decides how to show that list. A program that reads the JSON needs one loop, whatever went wrong.

The formats have no date and no duration. Two runs over the same files can then be compared byte by byte, which is also how the tests know that the number of threads does not matter.

The file for a report is created before the contract is read. A path that cannot be written is found out in the first second and not after ten minutes, and a run that ends early leaves an empty file, never the report of the day before. The format comes from the extension, and other extensions are refused. An option that took any name would one day write a report over `sales.csv`.

### What is a test in JUnit

The obvious mapping is one failed test for each problem. But then the names of the tests change with the data, a good file has no tests, and a CI service cannot say since when something fails. Here the tests are what the contract asks for: the structure of the file, each column, each key, reference and rule. A good and a bad file have the same tests.

This raises a question that text can leave open. When a file ends in the middle of a quoted cell, a column without failures so far has not passed, since the rest of it was never seen. It is reported as skipped, and so is a rule that needs a missing column.

JUnit has no warnings. A test with warnings passes, as the exit status does, and the text goes to `system-out`.

### Text from a file nobody trusts

The HTML report shows text from the file, and it will be opened by people in their mail. All text goes through one function that escapes it, and a content security policy in the page forbids scripts and anything from the network. Either one stops a script on its own. A test uses markup in file names and values.

Text that nobody meant as an attack can also mislead. `web` with a zero-width space at the end is not in the list of channels, and the report used to say so next to a value that looked right. Letters that take no space, that look like a common space, that turn the direction of the text or that control a terminal are now written by their number, as in `web\u{200b}`. The names of the files go through the same function.

### Exit status

A file that breaks the contract (1) and a check that could not run or had no sound reference (2) are different problems for whoever is on call, so a scheduler can tell them apart. A damaged Parquet file belongs to the first kind: the disk worked, the delivery did not. A read error in the middle of a file is never reported as a verdict, and neither is a full disk while keys are being written.

The status has to survive what happens around the program. Rust ends a program that panics with 101, and its usual way to print an error panics when nobody can read it. With its error output closed at the other end, a check of a missing file gave 101 instead of 2. Errors are now written without that risk, and a defect of the program itself ends with 2, because the file was not checked.

## Comparing two deliveries

### What `compare` compares

A contract says what is always true. It cannot say that store 12 sells something every day, or that a third of the sales have a discount. Comparing with a delivery that was right finds these cases without anyone writing them down.

Two programs could be asked "what changed?":

- **Which rows changed**, joining both files by a key. Right for two versions of the same table and useless here, because the sales of today are all different from the sales of yesterday.
- **Whether both files look like the same kind of file.** This is what `compare` does, column by column.

Each column is summarized while it is read: empty and unreadable cells, the count of each value up to 1,000 values, and a histogram of sizes. Text uses its length as its size. The summaries of the pieces of a file are added together, so the reading in parallel described above works without changes. Everything in a summary is a count, a sum or a limit, and the order of the pieces makes no difference.

The rules of the contract are not checked, only the types. The previous file was already checked, and repeating its failures would hide the changes.

### A histogram in three digits

Comparing two columns of prices needs their distributions, and keeping every value would take as much memory as the file. Sketches such as t-digest or KLL solve this with small random or approximate structures, whose result depends on the order of the data or on a seed. A report that changes between runs was already ruled out.

The histogram here groups numbers by their first three digits and their power of ten: 19.99 and 19.9 go to the same group, 1,234,567 goes to 1,230,000. The error is below 1% at any size, there are at most 900 groups for each power of ten, and adding two histograms is adding their counts. No floating point is involved, so every machine agrees about the group of a number.

The limits of the groups are also numbers a person can read, which leads to the message. The two-sample [Kolmogorov-Smirnov distance](https://en.wikipedia.org/wiki/Kolmogorov%E2%80%93Smirnov_test) is the largest difference between two cumulative distributions, and the place where it happens says what it means: "97.5% were below 27.7, 63.7% are now".

### Large enough, and not by chance

There are two ways to be wrong. With ten million rows, any difference at all is statistically significant: the authors of Evidently measured that the usual test reports a [shift of 0.5%](https://evidentlyai.com/blog/data-drift-detection-large-datasets) from 100,000 rows on. With fifty rows, a store that usually has two sales can have none.

So a change has to pass two tests. It must be **large**, by a limit the contract can set in plain percentages. And it must be **unlikely by chance**, less than one in a thousand:

| Change | Large | Unlikely by chance |
| --- | --- | --- |
| Rows | Difference in percent | Poisson counts |
| Empty cells, mix of values | Share of the cells that changed place | Two-sample chi-squared, with rare values put together |
| Size of numbers, length of texts | Kolmogorov-Smirnov distance | Its limit for two samples |
| A value in only one file | Share it had | If its rows had been dealt at random between the two files, all of them falling on one side |

The last line took two attempts. The first version asked how likely it is to miss a value that has 5% of the rows, using the share seen in the first file as if it were exact. On pairs of files of 100 rows drawn from the same source, it reported a change in 116 of 1,000. A share measured in 100 rows is itself uncertain, and in a column with 40 stores there are 40 chances to be wrong. Now both files are treated alike and the limit is divided by the number of different values. The same experiment gives 3 in 1,000, and a shorter version of it is among the tests.

The price is that small files hide some changes. Between two files of the same size, a value has to appear at least 10 times, or 16 in a column with 40 values, before its absence means anything. In a short file where nearly every value is different, replacing all of them can go unnoticed.

These tests assume that rows are independent. Real rows are not, since one customer buys five things at once. The result is a filter against noise and not a proof, which is why no probability is shown.

### One change, one message

A store that disappears also makes the share of every other store grow. Reported one by one, that is a page of changes with one cause. The mix is therefore calculated only among the values present in both files, after setting aside the ones that disappeared or are new.

The same store also moves the distribution of the store numbers. When the values explain at least as much as the distribution, only the values are reported. Decimal columns work the other way around: if a third of the prices arrive in cents, "higher than before" is the news, and a list of prices never seen before is not.

### The same file twice

A common mistake is to send yesterday's file with a new name, and it would look perfectly stable. Each row is turned into a 128-bit fingerprint like the ones used for keys, and the fingerprints of a file are added up. Addition does not depend on order, so a file sorted in another way, or converted to Parquet, still has the same sum.

## Tests and releases

### Tests that look for the smallest failure

Examples show that a rule works. They do not show that nothing else happens, and a checker is wrong in both cases: when it misses a mistake and when it invents one.

The main test builds a table together with the list of mistakes it put there. A row can have a letter in a number, a date in February 31, a lost cell, a null byte. The table is then written in a random notation, with any delimiter, encoding, line ending and quotes, and with line breaks inside cells. The report must have exactly the mistakes of the list, in the right lines. The list comes from the generator, which knows nothing about how the checker works.

Conditions are tested in the same way. A random tree is written as text, with only the parentheses it needs, and evaluated directly with whole numbers and three-valued logic. If the parser gave `and` and `or` the wrong precedence, both results would differ.

These tests were random programs of their own at first. They found failures, but a failure came as a file of sixty rows. [proptest](https://crates.io/crates/proptest) removes everything that is not needed, and a mistake in the generator itself, a note one character longer than the limit, came back as one row. The seeds are different in each run. A fixed seed would only repeat the cases that already pass.

To know that the tests can fail, 16 mistakes were made on purpose in the code, one at a time. Two went through, and each one became a test.

### One program for each system

The program is built on the four systems it is published for, unpacked from its own archive and run on the examples. Nothing is published for a system where it was not tried.

For Linux there were two options. A program linked with musl runs on any distribution, and one linked with glibc needs a version as new as the one it was built with. The static one was about 65% slower. On the CSV of the benchmark, with two threads, it took 5.57 s against 3.30 s. A third of its time went to copying short pieces of text, and the copy of musl is slow to start. The published program uses glibc. It needs version 2.34, from 2021, and the build fails if a newer one becomes necessary.

Optimizing the program as a whole, with its libraries, made checks without `unique` 12% to 19% faster and the file a third smaller. It takes about ten seconds more to compile.

The programs are packed at every change, by the same jobs that run the tests. A mistake in the packaging is then found on an ordinary day and not on the day of a release. It also asks GitHub for one macOS machine instead of two.

Sometimes no macOS machine is free and GitHub gives up after 15 minutes, with every other job green. A small [workflow](../.github/workflows/retry.yml) repeats the job when it never started. A job that started and failed is never repeated, since that would hide a test that fails now and then.

A release starts from the version in `Cargo.toml`. When it has no tag yet and every test passed, the tag is created together with the release and the programs of that same run. If one system fails, nothing is published and the next change tries again.

## Not covered

- The summary of a delivery cannot be saved, so `compare` needs the old file. A summary has a fixed size and would be small.
- `compare` looks at one column at a time. A price that changed in a single store can hide in the whole column.
- `infer` uses one processor. Its evidence can be merged like the summaries of `compare`, so the same division into blocks would work.
- Merging keys is done by one thread at a time. On many processors, the table could be divided by the first bits of the fingerprint. There was no such machine to measure it on.
- When two files with quoted headers and the invisible mark of Excel are joined, the second header is reported as a row with misplaced quotes and wrong values.
