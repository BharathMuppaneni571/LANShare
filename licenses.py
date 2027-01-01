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


def read(file):
    return file.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip()


def licence_files(pkg):
    folder = Path(pkg["manifest_path"]).parent
    files = [f for f in folder.iterdir() if f.is_file() and NOTICE_FILE.match(f.name) and f.suffix not in (".rs", ".toml")]
    return sorted(files) + sorted(folder.glob("fonts/*.txt"))  # egui's fonts have licences of their own


def notices(pkg, packages):
    texts = [read(f) for f in licence_files(pkg)]
    if pkg["name"] != "epaint_default_fonts" and texts:
        return texts
    for name, opening in (("Apache-2.0", "Apache License"), ("BSL-1.0", "Boost Software License")):
        if pkg["license"] == name:  # its text is the same for everyone, so another library's copy will do
            same = (t for p in packages for t in map(read, licence_files(p)) if t.startswith(opening))
            return [next(same)]
    if "MIT" not in re.split(r" OR |/|[()]", pkg["license"] or ""):
        sys.exit(f"{pkg['name']} {pkg['version']} ({pkg['license']}) has no licence file: add its text by hand")
    owner = ", ".join(re.sub(r"\s*<.*?>", "", a) for a in pkg["authors"]) or f"The {pkg['name']} authors"
    return texts + [f"MIT License\n\nCopyright (c) {owner}\n\n{MIT}"]


def main():
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    target = sys.argv[1]
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target]))
    packages = shipped(meta)
    users = defaultdict(list)  # the same text is printed once, with everyone who uses it
    for p in packages:
        for text in notices(p, packages):
            users[text].append(f"{p['name']} {p['version']}")
    users[f"MIT License\n\nCopyright (c) The Rust Project Contributors\n\n{MIT}"].append("Rust standard library")
    users[f"MIT License\n\nCopyright (c) 2013-2023 Cole Bemis\n\n{MIT}"].append("Feather (gear icon)")
    window = not target.endswith("-musl")  # the static Linux program has no window, so no font either
    if window:
        users[read(Path(__file__).parent / "assets/fonts/Inter-LICENSE.txt")].append("Inter (font)")
    if target.endswith("-musl"):
        users[f"MIT License\n\nCopyright (c) 2005-2020 Rich Felker, et al.\n\n{MIT}"].append("musl libc")

    print("LAN Share is built with the open-source software below. Each part is under its own licence.\n")
    for p in packages:
        print(f"- {p['name']} {p['version']}: {p['license']}")
    print("- Rust standard library: MIT OR Apache-2.0")
    print("- Feather (gear icon): MIT")
    if window:
        print("- Inter (font): OFL-1.1")
    if target.endswith("-musl"):
        print("- musl libc: MIT")
    for text, names in users.items():
        print(f"\n{'=' * 80}\n{', '.join(names)}\n{'=' * 80}\n\n{text}")


main()
