# sheetguard in a pipeline

## What each status asks for

| Status | Meaning | Who acts |
| --- | --- | --- |
| 0 | Every file can be loaded | Nobody |
| 1 | A file breaks the contract | Whoever sends the file |
| 2 | Nothing is known about a file: the contract has a mistake, a file or a reference could not be read, a report could not be written | Whoever runs the pipeline |
| Other | The system stopped the program, 137 for example when memory ran out | Whoever runs the pipeline |

With several files the highest status wins. A damaged file is a status 1, because the disk worked and the delivery did not. A file that does not exist is a status 2.

Anything other than 0 must stop the load. A script that only looks for 1 would load files that nobody checked.

## A folder where files arrive

[examples/receive.sh](../examples/receive.sh) checks one delivery and moves it to `accepted` or to `rejected`, with a page that explains why. A file that could not be checked stays where it is, and the script ends with 2 so that the scheduler calls someone.

```bash
status=0
sheetguard check --contract "$contract" --output "$report" "$delivery" || status=$?

mkdir -p accepted rejected
case "$status" in
  0)
    mv "$delivery" accepted/
    rm "$report"
    ;;
  1)
    mv "$delivery" "$report" rejected/
    ;;
  *)
    echo "$delivery was not checked and stays where it is" >&2
    exit "$status"
    ;;
esac
```

`|| status=$?` is what keeps `set -e` from ending the script at the first bad file.

## GitHub Actions

```yaml
- name: Install sheetguard
  run: |
    url=https://github.com/LucasCarreiro/sheetguard/releases/download/v0.1.0
    curl -sSfLO "$url/sheetguard-linux-x86_64.tar.gz"
    curl -sSfL "$url/SHA256SUMS" | sha256sum --check --ignore-missing
    tar xzf sheetguard-linux-x86_64.tar.gz
    echo "$PWD/sheetguard-linux-x86_64" >> "$GITHUB_PATH"
- name: Check the files in the repository
  run: sheetguard check --contract data/stores.toml --output stores.html data/stores.csv
- uses: actions/upload-artifact@v7
  if: failure()
  with:
    name: report
    path: stores.html
```

The version is fixed on purpose: a new release should not change the result of an old pipeline by surprise. [reports.md](reports.md#junit) has an example for GitLab, which shows each column of the contract as a test.

## Where the programs come from

Each release is built by the [workflow of this repository](../.github/workflows/release.yml), after the tests. GitHub signs a statement with the commit and the workflow that produced each file, and this command verifies it:

```console
gh attestation verify sheetguard-linux-x86_64.tar.gz --repo LucasCarreiro/sheetguard
```
