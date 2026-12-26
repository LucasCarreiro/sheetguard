# Benchmark

```console
python3 benchmark/run.py
python3 benchmark/run.py --rows 30000000 --runs 1
```

The script builds the program, writes a CSV and a Parquet file with the same invented sales, checks them and prints the tables below. It needs Python 3.9 or newer, Linux or macOS, and about 1 GiB of disk for 10 million rows. The files are the same on every machine and stay in `target/benchmark`.

A row has nine cells: an order number, a date, a store, a barcode, a quantity, two prices with decimal commas, a channel and an optional note, sometimes quoted. [The contract](../benchmark/sales.toml) checks types, limits, patterns and a list of values, and one rule across columns: the total has to match the quantity times the price. One row in every 250,000 is wrong. The "unique key" is the order number, different in nearly every row.

If two runs with the same contract print different reports, the script stops with an error. The number of threads and the memory for keys must never change a report.

## 10 million rows

Intel(R) Xeon(R) Processor @ 2.10GHz, 2 processors, Linux, rustc 1.100.1 (20ddd0171 2026-11-25). The fastest of three runs.

| File | Checks | Threads | Time | Rows per second | Peak memory |
| --- | --- | ---: | ---: | ---: | ---: |
| csv, 661 MiB | cells and one rule | 1 | 6.61 s | 1.5 million | 18 MiB |
| csv, 661 MiB | cells and one rule | 2 | 3.62 s | 2.8 million | 19 MiB |
| csv, 661 MiB | the same and a unique key | 1 | 10.71 s | 0.9 million | 268 MiB |
| csv, 661 MiB | the same and a unique key | 2 | 5.99 s | 1.7 million | 309 MiB |
| csv, 661 MiB | the same, 32 MiB for keys | 2 | 5.76 s | 1.7 million | 62 MiB |
| parquet, 308 MiB | cells and one rule | 1 | 6.82 s | 1.5 million | 19 MiB |
| parquet, 308 MiB | cells and one rule | 2 | 3.05 s | 3.3 million | 26 MiB |
| parquet, 308 MiB | the same and a unique key | 1 | 10.18 s | 1.0 million | 278 MiB |
| parquet, 308 MiB | the same and a unique key | 2 | 5.45 s | 1.8 million | 341 MiB |
| parquet, 308 MiB | the same, 32 MiB for keys | 2 | 5.52 s | 1.8 million | 81 MiB |

## 30 million rows

Same machine, one run.

| File | Checks | Threads | Time | Rows per second | Peak memory |
| --- | --- | ---: | ---: | ---: | ---: |
| csv, 1,982 MiB | cells and one rule | 1 | 19.75 s | 1.5 million | 18 MiB |
| csv, 1,982 MiB | cells and one rule | 2 | 11.12 s | 2.7 million | 19 MiB |
| csv, 1,982 MiB | the same and a unique key | 1 | 36.13 s | 0.8 million | 268 MiB |
| csv, 1,982 MiB | the same and a unique key | 2 | 20.36 s | 1.5 million | 281 MiB |
| csv, 1,982 MiB | the same, 32 MiB for keys | 2 | 20.64 s | 1.5 million | 68 MiB |
| parquet, 924 MiB | cells and one rule | 1 | 20.69 s | 1.4 million | 19 MiB |
| parquet, 924 MiB | cells and one rule | 2 | 9.28 s | 3.2 million | 27 MiB |
| parquet, 924 MiB | the same and a unique key | 1 | 37.23 s | 0.8 million | 280 MiB |
| parquet, 924 MiB | the same and a unique key | 2 | 20.09 s | 1.5 million | 315 MiB |
| parquet, 924 MiB | the same, 32 MiB for keys | 2 | 20.46 s | 1.5 million | 84 MiB |

## Reading the numbers

- Without `unique`, memory is the same for 10 and 30 million rows. The operating system counts from the moment the script starts the program, so no value can be lower than the 18 MiB of the script itself.
- The second processor makes the check 1.8 times faster for CSV and 2.2 times for Parquet. More than twice is not a property of the program: this is a shared virtual machine, and single runs vary by 10% or more.
- With `unique`, the peak is the limit for keys (256 MiB unless `--key-memory` says otherwise) and some tens of MiB for each thread's work.
- A limit of 32 MiB did not cost time here. With 10 million rows it sends about 380 MiB to temporary files, which stayed in the memory that the system uses as disk cache. A busy machine or a slow disk would show a difference.
- Only two processors were available, so nothing is claimed about larger machines. [design.md](design.md) describes the two steps that run in sequence and what they cost.
