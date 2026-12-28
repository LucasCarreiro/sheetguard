import datetime
import decimal
from pathlib import Path

import duckdb
import pyarrow as pa
import pyarrow.parquet as pq

TESTS = Path(__file__).parent
EXAMPLES = TESTS.parent.parent / "examples"

moment = datetime.datetime(2026, 3, 5, 14, 30, 7, 123456)
day = datetime.date(2026, 2, 28)
price = decimal.Decimal("12.30")

table = pa.table(
    {
        "text": ["a", None, ""],
        "category": pa.array(["x", "y", "x"]).dictionary_encode(),
        "bytes": pa.array([b"ok", b"\xff", None]),
        "small": pa.array([-1, 0, 1], pa.int8()),
        "large": pa.array([2**64 - 1, 0, 1], pa.uint64()),
        "price": pa.array([price, None, -price], pa.decimal128(9, 2)),
        "huge": pa.array([price, None, decimal.Decimal(10**45)], pa.decimal256(60, 2)),
        "id": pa.array([1, 2, 3], pa.decimal128(38, 0)),
        "single": pa.array([19.99, 0.1, float("nan")], pa.float32()),
        "double": pa.array([19.99, 0.1 + 0.2, float("inf")], pa.float64()),
        "flag": [True, False, None],
        "day": [day, datetime.date(9999, 12, 31), None],
        "millis": pa.array([moment, None, None], pa.timestamp("ms")),
        "micros": pa.array([moment, None, None], pa.timestamp("us", tz="UTC")),
        "nothing": pa.nulls(3),
        "list": [[1], [], None],
        "clock": pa.array([moment.time()] * 3, pa.time64("us")),
    }
)
pq.write_table(table, TESTS / "pyarrow_v1.parquet", version="1.0", compression="gzip")
pq.write_table(
    table,
    TESTS / "pyarrow_v2.parquet",
    version="2.6",
    data_page_version="2.0",
    compression="zstd",
    row_group_size=2,
)
pq.write_table(
    table,
    TESTS / "pyarrow_int96.parquet",
    use_deprecated_int96_timestamps=True,
    compression="lz4",
    use_dictionary=False,
)

pq.write_table(
    pa.table({"units": pa.array(range(1000, 1040), pa.int32())}),
    TESTS / "pyarrow_checksums.parquet",
    use_dictionary=False,
    compression="none",
    write_page_checksum=True,
)

duckdb.execute(
    f"""
    copy (
        select
            'SO-' || lpad(n::varchar, 4, '0') as id,
            n::hugeint as big,
            (n * 1.25)::decimal(12, 2) as price,
            date '2026-01-01' + n::integer as day,
            timestamp '2026-01-01 08:00:00' + to_hours(n) as moment
        from range(400) numbers(n)
    ) to '{TESTS / "duckdb.parquet"}' (format parquet, compression brotli)
    """
)

stock = pa.table(
    {
        "store": [7, 7, 7, 12, 12, 12, 31, 31],
        "sku": ["TEA-01", "TEA-02", "MUG-10", "TEA-01", "TEA-01", "MUG-10", "tea-01", None],
        "barcode": [12345678905, 12345678912, 98765432109] * 2 + [12345678905, 12345678912],
        "counted_on": [datetime.date(2026, 3, d) for d in (2, 2, 2, 3, 3, 3, 4, 5)],
        "units": pa.array([40, 12, 0, 25, 25, -3, 18, 6], pa.int32()),
        "unit_cost": [4.9, 5.25, 11.2 * 3, 4.9, 4.9, 33.6, 4.9, 5.25],
    }
)
pq.write_table(stock, EXAMPLES / "stock.parquet")
