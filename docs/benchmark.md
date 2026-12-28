# Benchmark

```console
python3 benchmark/run.py
python3 benchmark/run.py --rows 30000000 --runs 1
```

The script builds the program, writes a CSV and a Parquet file with the same invented sales, checks them, compares one with the other and prints the tables below. It needs Python 3.9 or newer, Linux or macOS, and about 1 GiB of disk for 10 million rows. The files are the same on every machine and stay in `target/benchmark`.

A row has nine cells: an order number, a date, a store, a barcode, a quantity, two prices with decimal commas, a channel and an optional note, sometimes quoted. [The contract](../benchmark/sales.toml) checks types, limits, patterns and a list of values, and one rule across columns: the total has to match the quantity times the price. One row in every 250,000 is wrong. The "unique key" is the order number, different in nearly every row.

If two runs with the same contract print different reports, the script stops with an error. The number of threads and the memory for keys must never change a report.

## 10 million rows

Intel(R) Xeon(R) Processor @ 2.30GHz, 2 processors (2 cores), Linux, rustc 1.100.1 (20ddd0171 2026-11-25). The fastest of three runs. The last two lines compare the CSV with the same rows in Parquet, 20 million rows in total.

| File | Checks | Threads | Time | Rows per second | Peak memory |
| --- | --- | ---: | ---: | ---: | ---: |
| csv, 661 MiB | cells and one rule | 1 | 5.67 s | 1.8 million | 18 MiB |
| csv, 661 MiB | cells and one rule | 2 | 3.32 s | 3.0 million | 18 MiB |
| csv, 661 MiB | the same and a unique key | 1 | 9.39 s | 1.1 million | 267 MiB |
| csv, 661 MiB | the same and a unique key | 2 | 5.48 s | 1.8 million | 277 MiB |
| csv, 661 MiB | the same, 32 MiB for keys | 2 | 5.56 s | 1.8 million | 56 MiB |
| parquet, 308 MiB | cells and one rule | 1 | 5.43 s | 1.8 million | 18 MiB |
| parquet, 308 MiB | cells and one rule | 2 | 2.72 s | 3.7 million | 26 MiB |
| parquet, 308 MiB | the same and a unique key | 1 | 9.03 s | 1.1 million | 278 MiB |
| parquet, 308 MiB | the same and a unique key | 2 | 4.63 s | 2.2 million | 300 MiB |
| parquet, 308 MiB | the same, 32 MiB for keys | 2 | 5.50 s | 1.8 million | 73 MiB |
| csv and parquet, 968 MiB | compared with each other | 1 | 16.39 s | 1.2 million | 18 MiB |
| csv and parquet, 968 MiB | compared with each other | 2 | 8.45 s | 2.4 million | 27 MiB |

## 30 million rows

Same machine, one run.

| File | Checks | Threads | Time | Rows per second | Peak memory |
| --- | --- | ---: | ---: | ---: | ---: |
| csv, 1,982 MiB | cells and one rule | 1 | 19.21 s | 1.6 million | 18 MiB |
| csv, 1,982 MiB | cells and one rule | 2 | 9.93 s | 3.0 million | 18 MiB |
| csv, 1,982 MiB | the same and a unique key | 1 | 35.77 s | 0.8 million | 267 MiB |
| csv, 1,982 MiB | the same and a unique key | 2 | 18.98 s | 1.6 million | 279 MiB |
| csv, 1,982 MiB | the same, 32 MiB for keys | 2 | 22.65 s | 1.3 million | 65 MiB |
| parquet, 924 MiB | cells and one rule | 1 | 17.88 s | 1.7 million | 18 MiB |
| parquet, 924 MiB | cells and one rule | 2 | 8.55 s | 3.5 million | 27 MiB |
| parquet, 924 MiB | the same and a unique key | 1 | 35.73 s | 0.8 million | 278 MiB |
| parquet, 924 MiB | the same and a unique key | 2 | 24.09 s | 1.2 million | 304 MiB |
| parquet, 924 MiB | the same, 32 MiB for keys | 2 | 20.18 s | 1.5 million | 80 MiB |
| csv and parquet, 2,905 MiB | compared with each other | 1 | 49.35 s | 1.2 million | 18 MiB |
| csv and parquet, 2,905 MiB | compared with each other | 2 | 27.71 s | 2.2 million | 28 MiB |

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

## Reading the numbers

- Without `unique`, memory is the same for 10 and 30 million rows. The operating system counts from the moment the script starts the program, so no value can be lower than the script itself, 16 to 18 MiB.
- A second core makes the work on 10 million rows 1.7 to 2 times faster. These are shared virtual machines and single runs vary by 10% or more, which is why the table of 30 million rows has a case above 2 and another at 1.5.
- Processors that share a core add much less: from 2 to 4 threads the runner gains 1% to 27%.
- With `unique`, the peak is the limit for keys (256 MiB unless `--key-memory` says otherwise) and 10 to 20 MiB for the work of each thread.
- With 10 million rows, a limit of 32 MiB sends about 380 MiB to temporary files. It cost from 1% to 19% here. A slow disk would cost more.
- Comparing costs 40% to 55% more than checking the same two files. Every cell is counted and every row gets a fingerprint.
- No machine with more than two cores was available, so nothing is claimed about larger ones. [design.md](design.md) describes the two steps that run in sequence and what they cost.
