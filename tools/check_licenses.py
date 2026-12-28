"""Offline inventory and notice check for Thermo. Python 3.11+, no packages."""
from __future__ import annotations

import argparse
import hashlib
import json
import re
import tomllib
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "licenses"


def require(condition, reason):
    if not condition:
        raise SystemExit(f"ERROR: {reason}")


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read_toml(path):
    return tomllib.loads(path.read_text(encoding="utf-8"))


def rust_inventory(write):
    locked = read_toml(ROOT / "Cargo.lock")["package"]
    crates = {p["name"] + "-" + p["version"]: p for p in locked if "source" in p}
    vendor = ROOT / "vendor"
    installed = {d.name for d in vendor.iterdir() if d.is_dir()}
    require(installed == crates.keys(), f"vendor vs lock: {installed ^ crates.keys()}")
    sections = {}
    report = []
    for key, package in sorted(crates.items()):
        root = vendor / key
        meta = read_toml(root / "Cargo.toml")["package"]
        require(key == meta["name"] + "-" + meta["version"], "identity: " + key)
        sums = json.loads((root / ".cargo-checksum.json").read_bytes())
        require(sums["package"] == package["checksum"], "checksum: " + key)
        require(sums["files"], "empty vendor checksums: " + key)
        present = {p.relative_to(root).as_posix() for p in root.rglob("*") if p.is_file()}
        require(present == set(sums["files"]) | {".cargo-checksum.json"}, "file list: " + key)
        notices = []
        for rel, expected in sorted(sums["files"].items()):
            path = root / rel
            require(sha(path) == expected, f"changed: {path}")
            if (re.search(r"licen[cs]e|copying|notice|copyright", path.name, re.I)
                    or rel.lower().startswith("licenses/")) and path.suffix != ".rs":
                notices.append(rel)
                text = path.read_text(encoding="utf-8-sig")
                sections.setdefault(text, []).append(f"{key}/{rel}")
        require(notices and meta.get("license"), "review license: " + key)
        report.append({"name": meta["name"], "version": meta["version"],
                       "license": meta["license"], "notices": notices,
                       "url": f'https://crates.io/crates/{meta["name"]}/{meta["version"]}',
                       "sha256": package["checksum"]})
    header = ("Rust crates distributed with Thermo\n"
              "All packages in Cargo.lock, including target-specific and build dependencies.\n"
              "Identical texts share a section. Paths are relative to vendor/.\n"
              "See rust.json for the declared license expressions and package checksums.\n\n")
    text = header + ("\n" + "-" * 76 + "\n\n").join(
        "\n".join(paths) + "\n\n" + body.rstrip("\n") + "\n" for body, paths in sections.items())
    files = {"Rust-dependencies.txt": text, "rust.json": json.dumps(report, indent=2) + "\n"}
    for name, value in files.items():
        dest = OUT / name
        if write:
            dest.write_bytes(value.encode())
        require(dest.read_bytes() == value.encode(), f"stale {name}, review and use --write-rust")
    print(f"Rust: {len(crates)} crates, {sum(len(p['notices']) for p in report)} license files")


def verify_dlls(directory):
    data = json.loads((OUT / "dotnet.json").read_bytes())
    expected = {a["file"] for a in data}
    actual = {f.name for f in directory.iterdir() if f.suffix.lower() == ".dll"}
    require(expected == actual and len(expected) == len(data), f"unexpected DLL set: {actual ^ expected}")
    for item in data:
        file = directory / item["file"]
        require(sha(file) == item["sha256"], f"changed: {file}")
        require(item["license"] and item["notices"] and item["version"], f"review: {file}")
        for notice in item["notices"]:
            require((OUT / notice).is_file(), "missing " + notice)
    print(f"{directory.name}: {len(data)} DLLs")


def verify_modules():
    with zipfile.ZipFile(OUT / "sources/LibreHardwareMonitorLib-0.9.6.zip") as lib, \
            zipfile.ZipFile(OUT / "sources/PawnIO.Modules-0.2.2.zip") as modules:
        hashes = dict(re.findall(r"^(\w+\.bin)  ([0-9a-f]{64})$",
                                 (OUT / "PawnIO.Modules.txt").read_text(encoding="utf8"), re.M))
        require(len(hashes) == 12, "module count")
        for file, digest in hashes.items():
            body = lib.read("LibreHardwareMonitorLib/Resources/PawnIo/" + file)
            require(hashlib.sha256(body).hexdigest() == digest, file)
            require(modules.read(Path(file).stem + ".p"), "missing module source")
        require(modules.read("COPYING") == (OUT / "LGPL-2.1.txt").read_bytes(), "LGPL text")
        require(len([n for n in modules.namelist() if n.endswith(".inc")]) == 6, "PawnIO includes")
        require(lib.testzip() is None and modules.testzip() is None, "source archive damaged")
        print(f"PawnIO: {len(hashes)} matching modules and source paths")


def verify_release(path):
    verify_dlls(path / "sensors")
    for item in ["Thermo.exe", "sensors/Probe.exe", "sensors/Probe.exe.config"]:
        require((path / item).is_file(), "missing " + item)
    for name in ["LICENSE", "THIRD_PARTY_NOTICES.md", "README.txt"]:
        require((ROOT / name).read_bytes() == (path / name).read_bytes(), "release " + name)
    for f in OUT.rglob("*"):
        if f.is_file():
            require(sha(f) == sha(path / f.relative_to(ROOT)), f"release {f.name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write-rust", action="store_true", help="regenerate Rust notices only")
    parser.add_argument("--dist", type=Path, help="also check a portable distribution")
    args = parser.parse_args()
    require(read_toml(ROOT / "Cargo.toml")["package"]["license"] == "MIT", "project license")
    require("Sergey (sergey-xo)" in (ROOT / "LICENSE").read_text(encoding="utf8"), "copyright")
    rust_inventory(args.write_rust)
    verify_dlls(ROOT / "bridge/lib")
    verify_modules()
    for line in (OUT / "resources.sha256").read_text(encoding="utf8").splitlines():
        digest, name = line.split("  ", 1)
        require(sha(ROOT / name) == digest, "review asset " + name)
    for name in ["README.md", "BUILD.md", "THIRD_PARTY_NOTICES.md"]:
        text = (ROOT / name).read_text(encoding="utf8")
        for target in re.findall(r'\]\(([^ )]+)\)|<img [^>]*?src="([^"]+)"', text):
            link = target[0] or target[1]
            if not link.startswith(("https://", "http://", "#")):
                require((ROOT / link.split("#")[0]).exists(), "broken link " + link)
    if args.dist:
        verify_release(args.dist)
    print("OK")


if __name__ == "__main__":
    main()
