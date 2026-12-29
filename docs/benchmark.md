# Benchmark

```console
python3 benchmark/run.py
python3 benchmark/run.py --rows 30000000 --runs 1
```

The script builds the program, writes a CSV and a Parquet file with the same invented sales, checks them, compares one with the other and prints the tables below. It needs Python 3.9 or newer, Linux or macOS, and about 1 GiB of disk for 10 million rows. The files are the same on every machine and stay in `target/benchmark`.

A row has nine cells: an order number, a date, a store, a barcode, a quantity, two prices with decimal commas, a channel and an optional note, sometimes quoted. [The contract](../benchmark/sales.toml) checks types, limits, patterns and a list of values, and one rule across columns: the total has to match the quantity times the price. One row in every 250,000 is wrong. The "unique key" is the order number, different in nearly every row.

If two runs with the same contract print different reports, the script stops with an error. The number of threads and the memory for keys must never change a report.

## 10 million rows

sheetguard 0.1.1, Intel(R) Xeon(R) Processor @ 2.10GHz, 2 processors (2 cores), Linux, rustc 1.100.1 (20ddd0171 2026-11-25). The fastest of three runs. The last two lines compare the CSV with the same rows in Parquet, 20 million rows in total.

| File | Checks | Threads | Time | Rows per second | Peak memory |
| --- | --- | ---: | ---: | ---: | ---: |
| csv, 661 MiB | cells and one rule | 1 | 6.21 s | 1.6 million | 18 MiB |
| csv, 661 MiB | cells and one rule | 2 | 3.08 s | 3.2 million | 18 MiB |
| csv, 661 MiB | the same and a unique key | 1 | 9.09 s | 1.1 million | 268 MiB |
| csv, 661 MiB | the same and a unique key | 2 | 5.56 s | 1.8 million | 277 MiB |
| csv, 661 MiB | the same, 32 MiB for keys | 2 | 6.45 s | 1.6 million | 54 MiB |
| parquet, 308 MiB | cells and one rule | 1 | 5.07 s | 2.0 million | 18 MiB |
| parquet, 308 MiB | cells and one rule | 2 | 2.87 s | 3.5 million | 26 MiB |
| parquet, 308 MiB | the same and a unique key | 1 | 8.85 s | 1.1 million | 278 MiB |
| parquet, 308 MiB | the same and a unique key | 2 | 4.75 s | 2.1 million | 296 MiB |
| parquet, 308 MiB | the same, 32 MiB for keys | 2 | 5.61 s | 1.8 million | 70 MiB |
| csv and parquet, 968 MiB | compared with each other | 1 | 17.43 s | 1.1 million | 18 MiB |
| csv and parquet, 968 MiB | compared with each other | 2 | 8.71 s | 2.3 million | 28 MiB |

## 30 million rows

Same machine, one run.

| File | Checks | Threads | Time | Rows per second | Peak memory |
| --- | --- | ---: | ---: | ---: | ---: |
| csv, 1,982 MiB | cells and one rule | 1 | 21.31 s | 1.4 million | 18 MiB |
| csv, 1,982 MiB | cells and one rule | 2 | 9.51 s | 3.2 million | 18 MiB |
| csv, 1,982 MiB | the same and a unique key | 1 | 34.78 s | 0.9 million | 268 MiB |
| csv, 1,982 MiB | the same and a unique key | 2 | 18.72 s | 1.6 million | 280 MiB |
| csv, 1,982 MiB | the same, 32 MiB for keys | 2 | 20.39 s | 1.5 million | 60 MiB |
| parquet, 924 MiB | cells and one rule | 1 | 18.88 s | 1.6 million | 18 MiB |
| parquet, 924 MiB | cells and one rule | 2 | 8.99 s | 3.3 million | 27 MiB |
| parquet, 924 MiB | the same and a unique key | 1 | 33.78 s | 0.9 million | 279 MiB |
| parquet, 924 MiB | the same and a unique key | 2 | 18.18 s | 1.6 million | 303 MiB |
| parquet, 924 MiB | the same, 32 MiB for keys | 2 | 19.97 s | 1.5 million | 74 MiB |
| csv and parquet, 2,905 MiB | compared with each other | 1 | 53.74 s | 1.1 million | 18 MiB |
| csv and parquet, 2,905 MiB | compared with each other | 2 | 27.37 s | 2.2 million | 28 MiB |

## Four processors on two cores

The same 10 million rows on a GitHub runner, an Intel Xeon Platinum 8573C with 4 processors on 2 cores, rustc 1.101.0. The fastest of two runs, from the benchmark job of [this execution](https://github.com/LucasCarreiro/sheetguard/actions/runs/52224456337).

| File | Checks | Threads | Time | Rows per second | Peak memory |
| --- | --- | ---: | ---: | ---: | ---: |
| csv, 661 MiB | cells and one rule | 1 | 7.12 s | 1.4 million | 16 MiB |
| csv, 661 MiB | cells and one rule | 2 | 3.59 s | 2.8 million | 16 MiB |
| csv, 661 MiB | cells and one rule | 4 | 3.55 s | 2.8 million | 18 MiB |
| csv, 661 MiB | the same and a unique key | 1 | 10.99 s | 0.9 million | 267 MiB |
| csv, 661 MiB | the same and a unique key | 2 | 5.62 s | 1.8 million | 274 MiB |
| csv, 661 MiB | the same and a unique key | 4 | 5.32 s | 1.9 million | 277 MiB |
| csv, 661 MiB | the same, 32 MiB for keys | 4 | 6.02 s | 1.7 million | 60 MiB |
| parquet, 308 MiB | cells and one rule | 1 | 6.89 s | 1.5 million | 16 MiB |
| parquet, 308 MiB | cells and one rule | 2 | 3.54 s | 2.8 million | 25 MiB |
| parquet, 308 MiB | cells and one rule | 4 | 2.78 s | 3.6 million | 38 MiB |
| parquet, 308 MiB | the same and a unique key | 1 | 10.42 s | 1.0 million | 277 MiB |
| parquet, 308 MiB | the same and a unique key | 2 | 5.36 s | 1.9 million | 294 MiB |
| parquet, 308 MiB | the same and a unique key | 4 | 4.30 s | 2.3 million | 318 MiB |
| parquet, 308 MiB | the same, 32 MiB for keys | 4 | 5.00 s | 2.0 million | 90 MiB |
| csv and parquet, 968 MiB | compared with each other | 1 | 21.21 s | 0.9 million | 17 MiB |
| csv and parquet, 968 MiB | compared with each other | 2 | 10.79 s | 1.9 million | 26 MiB |
| csv and parquet, 968 MiB | compared with each other | 4 | 9.77 s | 2.0 million | 40 MiB |

## Next to Frictionless

[Frictionless](https://pypi.org/project/frictionless/) is the closest tool that already existed, and [design.md](design.md#existing-tools) says where the two disagree. [frictionless.json](../benchmark/frictionless.json) is the contract of the benchmark in its format, without the number of decimals and the rule about the total, which its schemas cannot describe. One million rows, one thread, the fastest of three runs, on the machine of the first table:

| Program | Time | Peak memory | Found |
| --- | ---: | ---: | --- |
| Frictionless 5.21.0, Python 3.13 | 18.37 s | 74 MiB | the 2 wrong cells |
| sheetguard 0.1.1 | 0.61 s | 14 MiB | the 2 wrong cells and the wrong total |

```console
cargo run --release --example generate -- 1000000 target/sales.csv
pip install frictionless==5.21.0
time frictionless validate target/sales.csv --schema benchmark/frictionless.json
time sheetguard check --contract benchmark/sales.toml --threads 1 target/sales.csv
```

## Reading the numbers

- Without `unique`, memory is the same for 10 and 30 million rows. The operating system counts from the moment the script starts the program, so no value can be lower than the script itself, 16 to 18 MiB.
- A second core makes the work on 10 million rows 1.6 to 2 times faster. These are shared virtual machines and single runs vary by 10% or more, which is why the table of 30 million rows has two cases above 2.
- Processors that share a core add much less: from 2 to 4 threads the runner gains 1% to 27%.
- With `unique`, the peak is the limit for keys (256 MiB unless `--key-memory` says otherwise) and 10 to 20 MiB for the work of each thread.
- With 10 million rows, a limit of 32 MiB sends about 380 MiB to temporary files. It cost from 16% to 18% here. A slow disk would cost more.
- Comparing costs 45% to 55% more than checking the same two files. Every cell is counted and every row gets a fingerprint.
- No machine with more than two cores was available, so nothing is claimed about larger ones. [design.md](design.md) describes the two steps that run in sequence and what they cost.
