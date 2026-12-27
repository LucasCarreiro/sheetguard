# Benchmark

```console
python3 benchmark/run.py
python3 benchmark/run.py --rows 30000000 --runs 1
```

The script builds the program, writes a CSV and a Parquet file with the same invented sales, checks them, compares one with the other and prints the tables below. It needs Python 3.9 or newer, Linux or macOS, and about 1 GiB of disk for 10 million rows. The files are the same on every machine and stay in `target/benchmark`.

A row has nine cells: an order number, a date, a store, a barcode, a quantity, two prices with decimal commas, a channel and an optional note, sometimes quoted. [The contract](../benchmark/sales.toml) checks types, limits, patterns and a list of values, and one rule across columns: the total has to match the quantity times the price. One row in every 250,000 is wrong. The "unique key" is the order number, different in nearly every row.

If two runs with the same contract print different reports, the script stops with an error. The number of threads and the memory for keys must never change a report.

## 10 million rows

Intel(R) Xeon(R) Processor @ 2.10GHz, 2 processors (2 cores), Linux, rustc 1.100.1 (20ddd0171 2026-11-25). The fastest of three runs.

| File | Checks | Threads | Time | Rows per second | Peak memory |
| --- | --- | ---: | ---: | ---: | ---: |
| csv, 661 MiB | cells and one rule | 1 | 7.34 s | 1.4 million | 18 MiB |
| csv, 661 MiB | cells and one rule | 2 | 3.81 s | 2.6 million | 18 MiB |
| csv, 661 MiB | the same and a unique key | 1 | 10.69 s | 0.9 million | 268 MiB |
| csv, 661 MiB | the same and a unique key | 2 | 5.88 s | 1.7 million | 277 MiB |
| csv, 661 MiB | the same, 32 MiB for keys | 2 | 5.96 s | 1.7 million | 52 MiB |
| parquet, 308 MiB | cells and one rule | 1 | 5.92 s | 1.7 million | 18 MiB |
| parquet, 308 MiB | cells and one rule | 2 | 3.10 s | 3.2 million | 26 MiB |
| parquet, 308 MiB | the same and a unique key | 1 | 9.79 s | 1.0 million | 278 MiB |
| parquet, 308 MiB | the same and a unique key | 2 | 5.09 s | 2.0 million | 295 MiB |
| parquet, 308 MiB | the same, 32 MiB for keys | 2 | 4.99 s | 2.0 million | 77 MiB |

## 30 million rows

Same machine, one run.

| File | Checks | Threads | Time | Rows per second | Peak memory |
| --- | --- | ---: | ---: | ---: | ---: |
| csv, 1,982 MiB | cells and one rule | 1 | 21.11 s | 1.4 million | 18 MiB |
| csv, 1,982 MiB | cells and one rule | 2 | 10.77 s | 2.8 million | 19 MiB |
| csv, 1,982 MiB | the same and a unique key | 1 | 35.78 s | 0.8 million | 268 MiB |
| csv, 1,982 MiB | the same and a unique key | 2 | 20.36 s | 1.5 million | 278 MiB |
| csv, 1,982 MiB | the same, 32 MiB for keys | 2 | 19.40 s | 1.5 million | 60 MiB |
| parquet, 924 MiB | cells and one rule | 1 | 19.87 s | 1.5 million | 19 MiB |
| parquet, 924 MiB | cells and one rule | 2 | 9.22 s | 3.3 million | 27 MiB |
| parquet, 924 MiB | the same and a unique key | 1 | 35.64 s | 0.8 million | 279 MiB |
| parquet, 924 MiB | the same and a unique key | 2 | 18.57 s | 1.6 million | 299 MiB |
| parquet, 924 MiB | the same, 32 MiB for keys | 2 | 19.65 s | 1.5 million | 80 MiB |

## Comparing two files

The 10 million rows in CSV compared with the same rows in Parquet, 20 million rows in total. The fastest of three runs on a machine of the same model, one day after the tables above. The first two lines are from the same day and show that it was a slower one.

| File | Checks | Threads | Time | Rows per second | Peak memory |
| --- | --- | ---: | ---: | ---: | ---: |
| csv, 661 MiB | cells and one rule | 2 | 4.04 s | 2.5 million | 18 MiB |
| parquet, 308 MiB | cells and one rule | 2 | 3.67 s | 2.7 million | 27 MiB |
| csv and parquet, 968 MiB | compared with each other | 1 | 21.60 s | 0.9 million | 18 MiB |
| csv and parquet, 968 MiB | compared with each other | 2 | 11.19 s | 1.8 million | 28 MiB |

Both files have the same rows, and `compare` says so.

## Four processors on two cores

The same 10 million rows on a GitHub runner, an Intel Xeon Platinum 8573C with 4 processors on 2 cores, rustc 1.101.0. The fastest of two runs, from [this execution](https://github.com/LucasCarreiro/sheetguard/actions/runs/52053864345).

| File | Checks | Threads | Time | Rows per second | Peak memory |
| --- | --- | ---: | ---: | ---: | ---: |
| csv, 661 MiB | cells and one rule | 1 | 7.53 s | 1.3 million | 16 MiB |
| csv, 661 MiB | cells and one rule | 2 | 3.84 s | 2.6 million | 16 MiB |
| csv, 661 MiB | cells and one rule | 4 | 3.66 s | 2.7 million | 20 MiB |
| csv, 661 MiB | the same and a unique key | 1 | 11.03 s | 0.9 million | 268 MiB |
| csv, 661 MiB | the same and a unique key | 2 | 5.57 s | 1.8 million | 273 MiB |
| csv, 661 MiB | the same and a unique key | 4 | 5.04 s | 2.0 million | 280 MiB |
| csv, 661 MiB | the same, 32 MiB for keys | 4 | 5.75 s | 1.7 million | 61 MiB |
| parquet, 308 MiB | cells and one rule | 1 | 7.85 s | 1.3 million | 17 MiB |
| parquet, 308 MiB | cells and one rule | 2 | 3.92 s | 2.6 million | 26 MiB |
| parquet, 308 MiB | cells and one rule | 4 | 3.09 s | 3.2 million | 39 MiB |
| parquet, 308 MiB | the same and a unique key | 1 | 11.21 s | 0.9 million | 278 MiB |
| parquet, 308 MiB | the same and a unique key | 2 | 5.72 s | 1.7 million | 296 MiB |
| parquet, 308 MiB | the same and a unique key | 4 | 4.55 s | 2.2 million | 317 MiB |
| parquet, 308 MiB | the same, 32 MiB for keys | 4 | 5.09 s | 2.0 million | 90 MiB |
| csv and parquet, 968 MiB | compared with each other | 1 | 22.29 s | 0.9 million | 17 MiB |
| csv and parquet, 968 MiB | compared with each other | 2 | 11.29 s | 1.8 million | 27 MiB |
| csv and parquet, 968 MiB | compared with each other | 4 | 10.06 s | 2.0 million | 41 MiB |

## Reading the numbers

- Without `unique`, memory is the same for 10 and 30 million rows. The operating system counts from the moment the script starts the program, so no value can be lower than the script itself, 16 to 18 MiB.
- A second core makes the check of 10 million rows 1.8 to 2 times faster. These are shared virtual machines and single runs vary by 10% or more, which is why the table of 30 million rows has a case above 2.
- Processors that share a core add much less: from 2 to 4 threads the runner gains 5% to 27%.
- With `unique`, the peak is the limit for keys (256 MiB unless `--key-memory` says otherwise) and 10 to 20 MiB for the work of each thread.
- With 10 million rows, a limit of 32 MiB sends about 380 MiB to temporary files. It cost nothing on the first machine and 12% to 14% on the runner. A slow disk would cost more.
- Comparing costs 45% to 50% more than checking the same two files. Every cell is counted and every row gets a fingerprint.
- No machine with more than two cores was available, so nothing is claimed about larger ones. [design.md](design.md) describes the two steps that run in sequence and what they cost.
