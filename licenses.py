#!/usr/bin/env python3
"""Prints the licence notices of every library built into the program for one target. Used by package.sh.

Usage: licenses.py <rust target, such as x86_64-pc-windows-msvc>
"""
import json
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

NOTICE_FILE = re.compile(r"(licen[cs]e|copying|copyright|notice|unlicense)", re.I)
# the MIT text, for a library that offers MIT but whose package has no licence file
MIT = (Path(__file__).parent / "LICENSE").read_text(encoding="utf-8").split("\n\n", 2)[2].strip()


def shipped(meta):
    """Packages compiled into the program: normal dependencies only, no build or test tools."""
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    packages = {p["id"]: p for p in meta["packages"]}
    root = meta["resolve"]["root"]
    seen, todo = set(), [root]
    while todo:
        for dep in nodes[todo.pop()]["deps"]:
            pkg = packages[dep["pkg"]]
            macro = any("proc-macro" in t["kind"] for t in pkg["targets"])  # runs while building, isn't shipped
            if dep["pkg"] not in seen and not macro and any(k["kind"] is None for k in dep["dep_kinds"]):
                seen.add(dep["pkg"])
                todo.append(dep["pkg"])
    return sorted((packages[i] for i in seen), key=lambda p: (p["name"], p["version"]))


def notices(pkg):
    folder = Path(pkg["manifest_path"]).parent
    files = sorted(f for f in folder.iterdir() if f.is_file() and NOTICE_FILE.match(f.name) and f.suffix not in (".rs", ".toml"))
    texts = [f.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip() for f in files]
    if texts:
        return texts
    if "MIT" not in re.split(r" OR |/", pkg["license"] or ""):
        sys.exit(f"{pkg['name']} {pkg['version']} ({pkg['license']}) has no licence file: add its text by hand")
    owner = ", ".join(re.sub(r"\s*<.*?>", "", a) for a in pkg["authors"]) or f"The {pkg['name']} authors"
    return [f"MIT License\n\nCopyright (c) {owner}\n\n{MIT}"]


def main():
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    target = sys.argv[1]
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target]))
    packages = shipped(meta)
    users = defaultdict(list)  # the same text is printed once, with everyone who uses it
    for p in packages:
        for text in notices(p):
            users[text].append(f"{p['name']} {p['version']}")
    users[f"MIT License\n\nCopyright (c) The Rust Project Contributors\n\n{MIT}"].append("Rust standard library")
    users[f"MIT License\n\nCopyright (c) 2013-2023 Cole Bemis\n\n{MIT}"].append("Feather (gear icon)")
    if target.endswith("-musl"):
        users[f"MIT License\n\nCopyright (c) 2005-2020 Rich Felker, et al.\n\n{MIT}"].append("musl libc")

    print("LAN Share is built with the open-source software below. Each part is under its own licence.\n")
    for p in packages:
        print(f"- {p['name']} {p['version']}: {p['license']}")
    print("- Rust standard library: MIT OR Apache-2.0")
    print("- Feather (gear icon): MIT")
    if target.endswith("-musl"):
        print("- musl libc: MIT")
    for text, names in users.items():
        print(f"\n{'=' * 80}\n{', '.join(names)}\n{'=' * 80}\n\n{text}")


main()
