# Benchmark

```console
python3 benchmark/run.py
python3 benchmark/run.py --rows 30000000 --runs 1
```

The script builds the program, writes a CSV and a Parquet file with the same invented sales, checks them and prints the tables below. It needs Python 3.9 or newer, Linux or macOS, and about 1 GiB of disk for 10 million rows. The files are the same on every machine and stay in `target/benchmark`.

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

## Reading the numbers

- Without `unique`, memory is the same for 10 and 30 million rows. The operating system counts from the moment the script starts the program, so no value can be lower than the 18 MiB of the script itself.
- The second processor makes the check of 10 million rows 1.9 times faster. This is a shared virtual machine and single runs vary by 10% or more, which is why the second table has a case above 2.
- With `unique`, the peak is the limit for keys (256 MiB unless `--key-memory` says otherwise) and 10 to 20 MiB for the work of each thread.
- A limit of 32 MiB did not cost time here. With 10 million rows it sends about 380 MiB to temporary files, which stayed in the memory that the system uses as disk cache. A busy machine or a slow disk would show a difference.
- Only two processors were available, so nothing is claimed about larger machines. [design.md](design.md) describes the two steps that run in sequence and what they cost.
