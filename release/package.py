import argparse
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import zipfile
from pathlib import Path

from licenses import third_party_licenses

ROOT = Path(__file__).resolve().parent.parent
OUTPUT = ROOT / "target" / "packages"
PROGRAM = "sheetguard.exe" if platform.system() == "Windows" else "sheetguard"
DOCUMENTS = ("README.md", "CHANGELOG.md", "LICENSE")
FOLDERS = ("docs", "examples")
NEWEST_GLIBC = 34
EXAMPLES = (
    (0, "check", "--contract", "examples/sales.toml", "examples/sales_ok.csv"),
    (1, "check", "--contract", "examples/stock.toml", "examples/stock.parquet"),
    (2, "check", "--contract", "examples/sales.toml", "examples/absent.csv"),
    (0, "infer", "examples/shipments.csv"),
)


def main() -> None:
    parser = argparse.ArgumentParser(description="Build, pack and try a release of sheetguard")
    parser.add_argument("system", help="system and processor for the name, such as linux-x86_64")
    name = f"sheetguard-{parser.parse_args().system}"

    subprocess.run(["cargo", "build", "--release", "--locked"], cwd=ROOT, check=True)
    folder = OUTPUT / name
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir(parents=True)
    shutil.copy2(ROOT / "target" / "release" / PROGRAM, folder)
    for document in DOCUMENTS:
        shutil.copy2(ROOT / document, folder)
    for documents in FOLDERS:
        shutil.copytree(ROOT / documents, folder / documents)
    licenses = folder / "THIRD-PARTY-LICENSES.txt"
    licenses.write_text(third_party_licenses(), encoding="utf-8")

    archive = pack(folder)
    try_out(archive, name)
    print(f"{archive.relative_to(ROOT)}, {archive.stat().st_size / 1_000_000:.1f} MB")


def pack(folder: Path) -> Path:
    files = sorted(file for file in folder.rglob("*") if file.is_file())
    names = [file.relative_to(folder.parent).as_posix() for file in files]
    if platform.system() == "Windows":
        archive = folder.with_name(f"{folder.name}.zip")
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as output:
            for file, name in zip(files, names, strict=True):
                output.write(file, name)
        return archive
    archive = folder.with_name(f"{folder.name}.tar.gz")
    with tarfile.open(archive, "w:gz") as output:
        for file, name in zip(files, names, strict=True):
            output.add(file, name, filter=without_owner)
    return archive


def without_owner(entry: tarfile.TarInfo) -> tarfile.TarInfo:
    entry.uid = entry.gid = 0
    entry.uname = entry.gname = ""
    return entry


def try_out(archive: Path, name: str) -> None:
    with tempfile.TemporaryDirectory() as folder:
        shutil.unpack_archive(archive, folder)
        unpacked = Path(folder) / name
        program = unpacked / PROGRAM
        version = f"sheetguard {package_version()}"
        output = subprocess.run([program, "--version"], capture_output=True, text=True, check=True)
        if output.stdout.strip() != version:
            sys.exit(f"expected {version}, found {output.stdout.strip()}")
        for expected, *args in EXAMPLES:
            status = subprocess.run([program, *args], cwd=unpacked, capture_output=True).returncode
            if status != expected:
                sys.exit(f"{' '.join(args)}: expected status {expected}, found {status}")
        if platform.system() == "Linux":
            check_glibc(program)


def package_version() -> str:
    manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    return manifest["package"]["version"]


def check_glibc(program: Path) -> None:
    needed = max(int(minor) for minor in re.findall(rb"GLIBC_2\.(\d+)", program.read_bytes()))
    if needed > NEWEST_GLIBC:
        sys.exit(f"needs glibc 2.{needed}, but 2.{NEWEST_GLIBC} was promised")
    print(f"needs glibc 2.{needed}")


if __name__ == "__main__":
    main()
