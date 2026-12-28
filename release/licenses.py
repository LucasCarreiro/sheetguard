import json
import re
import subprocess
from collections import defaultdict
from collections.abc import Iterator
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LICENSE_FILE = re.compile(r"licen[cs]e|copying|copyright|notice", re.IGNORECASE)
INTRODUCTION = """sheetguard is distributed under the MIT license, in the file LICENSE.
This program contains the standard library of Rust (MIT OR Apache-2.0,
https://github.com/rust-lang/rust) and the libraries below, under their own licenses."""


def main() -> None:
    print(third_party_licenses())


def third_party_licenses() -> str:
    names = []
    texts: dict[str, list[str]] = defaultdict(list)
    for package in sorted(linked_packages(), key=lambda package: package["name"]):
        title = f"{package['name']} {package['version']}"
        names.append(f"{title}: {package['license']}, {package['repository']}")
        for file in license_files(package):
            text = file.read_text(encoding="utf-8", errors="replace").strip()
            texts[text].append(title)
    sections = [INTRODUCTION, "\n".join(names)]
    for text, titles in texts.items():
        sections.append(f"{'=' * 80}\n{', '.join(titles)}\n\n{text}")
    return "\n\n".join(sections) + "\n"


def linked_packages() -> list[dict]:
    command = ["cargo", "metadata", "--locked", "--format-version", "1"]
    output = subprocess.run(
        [*command, "--filter-platform", host()], cwd=ROOT, stdout=subprocess.PIPE, check=True
    )
    metadata = json.loads(output.stdout)
    packages = {package["id"]: package for package in metadata["packages"]}
    dependencies = {node["id"]: node["deps"] for node in metadata["resolve"]["nodes"]}
    root = metadata["resolve"]["root"]
    linked = {root}
    waiting = [root]
    while waiting:
        for dependency in dependencies[waiting.pop()]:
            package = dependency["pkg"]
            is_linked = any(kind["kind"] is None for kind in dependency["dep_kinds"])
            if is_linked and package not in linked and not is_macro(packages[package]):
                linked.add(package)
                waiting.append(package)
    return [packages[package] for package in linked - {root}]


def host() -> str:
    output = subprocess.run(["rustc", "-vV"], stdout=subprocess.PIPE, text=True, check=True).stdout
    return next(line.split()[1] for line in output.splitlines() if line.startswith("host:"))


def is_macro(package: dict) -> bool:
    return any("proc-macro" in target["kind"] for target in package["targets"])


def license_files(package: dict) -> Iterator[Path]:
    folder = Path(package["manifest_path"]).parent
    files = [
        file
        for pattern in ("*", "*/LICENSE*")
        for file in sorted(folder.glob(pattern))
        if file.is_file() and LICENSE_FILE.match(file.name)
    ]
    chosen = [file for file in files if "MIT" in file.name]
    if " OR " in package["license"] and chosen:
        return iter(chosen)
    return iter(files)


if __name__ == "__main__":
    main()
