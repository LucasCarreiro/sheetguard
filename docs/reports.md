# Reports for other programs

`check` and `compare` print text. `--format json`, `--format junit` or `--format html` prints something else, and `--output FILE` writes a report to a file as well, in the format given by its extension: `.json`, `.xml` (JUnit) or `.html`. `--output` can be repeated, and the files are read only once.

```console
sheetguard check --contract examples/orders.toml --output orders.xml --output orders.html examples/orders.csv
```

Three things are true of every report:

- The report files are created before anything is read. If the run ends early, because of a mistake in the contract for example, they are left empty, so a report from yesterday is never taken for a new one.
- Reports have no date and no duration. The same files give the same bytes.
- Values are cut at 200 characters.

Text, JUnit and HTML show the letters that a screen would hide. A `web` with a zero-width space at the end is written `web\u{200b}`, a price with a no-break space is `1\u{a0}234`, and letters that turn the direction of the text or control a terminal are written in the same way. JSON keeps the value as it is in the file.

## JSON

### `check`

```json
{
  "version": 1,
  "contract": "examples/orders.toml",
  "status": "failed",
  "files": [
    {
      "file": "examples/orders.csv",
      "status": "failed",
      "rows": 8,
      "blank_lines": 0,
      "errors": 5,
      "warnings": 1,
      "problems": [
        {
          "rule": "reference",
          "severity": "error",
          "columns": [
            "store"
          ],
          "position": 3,
          "message": "not found in stores (store_id)",
          "count": 1,
          "samples": [
            {
              "line": 5,
              "values": [
                "99"
              ]
            }
          ]
        },
```

| Field | Meaning |
| --- | --- |
| `version` | Changes when a field changes its meaning or disappears. New fields can appear without a new version |
| `status` | `passed`, `warned`, `failed` or `not-checked`. For the run, the worst of its files |
| `reason` | Why a file was not checked. The other fields of the file are left out |
| `rule` | Name of the rule, from the list below |
| `columns` | Columns of the rule, in the same order as `values`. Empty for problems of whole rows |
| `position` | Position of the column in the file, when there is only one |
| `count` | Cells or rows that break the rule |
| `samples` | The first of them, with `line` in a CSV file or `row` in a Parquet file, and a `note` when there is more to say |

Values are always text, as they appear in the file.

| Problems of | `rule` |
| --- | --- |
| the file | `empty-file`, `other-format`, `file-encoding`, `delimiter`, `no-known-column`, `too-many-columns`, `broken-parquet`, `unclosed-quote`, `row-too-long`, `min-rows` |
| the header | `missing-column`, `unexpected-column`, `repeated-column`, `moved-column`, `stored-type` |
| rows | `field-count`, `quoting`, `null-bytes`, `repeated-header`, `final-newline` |
| cells | `encoding`, `required`, `type`, `decimals`, `range`, `length`, `pattern`, `one-of` |
| more than one cell | `unique`, `reference`, `condition` |

One line for each problem, with [jq](https://jqlang.org):

```console
sheetguard check -c examples/orders.toml -f json examples/orders.csv |
  jq -r '.files[] | .file as $file | .problems[]? | [$file, .rule, .count, .message] | @tsv'
```

### `compare`

```json
  "changes": [
    {
      "rule": "gone-values",
      "column": "store",
      "message": "no longer there: 1 value",
      "values": [
        {
          "value": "4",
          "previous": 65,
          "current": 0
        }
      ]
    },
```

`status` is `stable`, `changed` or `not-compared`. `changes` has the same changes as the text, and `values` the number of cells with each value. `rule` is one of `rows`, `same-rows`, `column`, `empty`, `unreadable`, `gone-values`, `new-values`, `mix`, `distribution`, `length` and `period`.

`columns` describes every column in both files, changed or not:

```json
    {
      "column": "unit_price",
      "type": "decimal",
      "compared": true,
      "previous": {
        "position": 6,
        "cells": 320,
        "empty": 0,
        "unreadable": 0,
        "different_values": 36,
        "min": "1.37",
        "median": "6.32",
        "mean": "9.4808",
        "max": "27.71"
      },
```

Numbers and dates are written as text, so no digit is lost. `different_values` is left out when there are more than 1,000. Medians have three significant digits.

## JUnit

Test reports in JUnit format are read by GitLab, Jenkins and most other CI services. Each file is a test suite, and what the contract asks for is the list of tests: one for the structure of the file, one for each column, one for each unique key, reference and rule.

```xml
    <testcase classname="examples/orders.csv" name="total"/>
    <testcase classname="examples/orders.csv" name="reason"/>
    <testcase classname="examples/orders.csv" name="order_id, item never repeats">
      <failure message="repeated, but must be unique together: 1 row" type="unique">repeated, but must be unique together: 1 row
  line 8  &quot;SO-0001&quot;, &quot;2&quot;  first seen in line 3</failure>
    </testcase>
```

The names of the tests come from the contract and not from the failures, so the list is the same every day and a CI service can show since when a test fails.

| Result | When |
| --- | --- |
| passed | Nothing is wrong. Warnings are in `system-out` |
| `failure` | At least one error |
| `skipped` | The test could not run: its column is missing, or the file could not be read to the end |
| `error` | The file could not be checked at all |

For `compare`, the suite is the current file and the tests are its rows and each compared column.

In GitLab:

```yaml
check-sales:
  script:
    - sheetguard check --contract sales.toml --output report.xml inbox/sales.csv
  artifacts:
    when: always
    reports:
      junit: report.xml
```

## HTML

One page with no script and nothing loaded from elsewhere, made to be sent to whoever produces the file. It follows the light or dark theme of the reader. Text from the file is escaped, and the page also tells the browser to run nothing, whatever it contains.
