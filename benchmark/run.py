import argparse
import os
import platform
import subprocess
import sys
import time
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MIB = 1024 * 1024
UNIQUE = '\n[[unique]]\ncolumns = ["order_id"]\n'


@dataclass(frozen=True)
class Case:
    files: tuple[Path, ...]
    contract: Path
    checks: str
    threads: int
    options: tuple[str, ...] = ()
    command: str = "check"


@dataclass(frozen=True)
class Run:
    seconds: float
    peak: int
    report: bytes


def main() -> None:
    parser = argparse.ArgumentParser(description="Measure sheetguard on a file of invented sales")
    parser.add_argument("--rows", type=int, default=10_000_000)
    parser.add_argument("--runs", type=int, default=3, help="runs of each case; the fastest counts")
    parser.add_argument("--folder", type=Path, default=ROOT / "target" / "benchmark")
    args = parser.parse_args()

    target = build()
    args.folder.mkdir(parents=True, exist_ok=True)
    files = [args.folder / f"sales_{args.rows}.{kind}" for kind in ("csv", "parquet")]
    for file in files:
        if not file.exists():
            subprocess.run([target / "examples" / "generate", str(args.rows), file], check=True)
    contract = ROOT / "benchmark" / "sales.toml"
    with_unique = args.folder / "sales_unique.toml"
    with_unique.write_text(contract.read_text() + UNIQUE)

    print(describe_machine())
    print(f"{args.rows:,} rows, fastest of {args.runs} runs\n")
    print("| File | Checks | Threads | Time | Rows per second | Peak memory |")
    print("| --- | --- | ---: | ---: | ---: | ---: |")
    reports: dict[tuple[tuple[Path, ...], Path], bytes] = {}
    for case in cases(files, contract, with_unique):
        runs = [measure(target / "sheetguard", case) for _ in range(args.runs)]
        report = reports.setdefault((case.files, case.contract), runs[0].report)
        if any(run.report != report for run in runs):
            sys.exit(f"{case} gave a different report")
        print(row(case, args.rows, min(run.seconds for run in runs), max(run.peak for run in runs)))


def build() -> Path:
    command = ["cargo", "build", "--release", "--locked", "--bins", "--examples"]
    subprocess.run(command, cwd=ROOT, check=True)
    return Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "release"


def cases(files: list[Path], contract: Path, with_unique: Path) -> list[Case]:
    processors = os.cpu_count() or 1
    threads = sorted({1, *(2**power for power in range(1, 8) if 2**power < processors), processors})
    found = []
    for file in files:
        for count in threads:
            found.append(Case((file,), contract, "cells and one rule", count))
        for count in threads:
            found.append(Case((file,), with_unique, "the same and a unique key", count))
        limit = ("--key-memory", "32")
        checks = "the same, 32 MiB for keys"
        found.append(Case((file,), with_unique, checks, processors, limit))
    for count in threads:
        both = tuple(files)
        found.append(Case(both, contract, "compared with each other", count, command="compare"))
    return found


def measure(program: Path, case: Case) -> Run:
    command: list[str | Path] = [program, case.command, "--contract", case.contract, *case.files]
    command += ["--threads", str(case.threads), *case.options]
    start = time.perf_counter()
    process = subprocess.Popen(command, stdout=subprocess.PIPE)
    assert process.stdout is not None
    report = process.stdout.read()
    _, status, usage = os.wait4(process.pid, 0)
    seconds = time.perf_counter() - start
    process.returncode = os.waitstatus_to_exitcode(status)
    if process.returncode != 1:
        sys.exit(f"{case} ended with status {process.returncode}")
    unit = 1 if sys.platform == "darwin" else 1024
    return Run(seconds, usage.ru_maxrss * unit, report)


def row(case: Case, rows: int, seconds: float, peak: int) -> str:
    size = sum(file.stat().st_size for file in case.files) / MIB
    rows *= len(case.files)
    cells = [
        f"{' and '.join(file.suffix[1:] for file in case.files)}, {size:,.0f} MiB",
        case.checks,
        str(case.threads),
        f"{seconds:.2f} s",
        f"{rows / seconds / 1e6:.1f} million",
        f"{peak / MIB:.0f} MiB",
    ]
    return f"| {' | '.join(cells)} |"


def describe_machine() -> str:
    information: dict[str, str] = {}
    if Path("/proc/cpuinfo").exists():
        for line in Path("/proc/cpuinfo").read_text().splitlines():
            name, _, value = line.partition(":")
            information.setdefault(name.strip(), value.strip())
    model = information.get("model name") or platform.processor() or platform.machine()
    processors = f"{os.cpu_count()} processors"
    if "cpu cores" in information:
        processors += f" ({information['cpu cores']} cores)"
    rust = subprocess.run(["rustc", "--version"], capture_output=True, text=True, check=True)
    return f"{model}, {processors}, {platform.system()}, {rust.stdout.strip()}"


if __name__ == "__main__":
    main()
