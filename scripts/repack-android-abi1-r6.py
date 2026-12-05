#!/usr/bin/env python3
"""Repackage the verified r5 ABI1 release with only the r6 web fixes."""
import argparse
import hashlib
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

p = argparse.ArgumentParser(description=__doc__)
p.add_argument("r5", type=Path)
p.add_argument("output", type=Path)
args = p.parse_args()
root = Path(__file__).resolve().parent.parent
expected = "344ed3c3a7b386aee97d88fd9ad225186f5e92d6d41cb2a8a7cc2de3082db67f"
if hashlib.sha256(args.r5.read_bytes()).hexdigest() != expected:
    raise SystemExit("Unrecognized r5 package")
if args.r5.resolve() == args.output.resolve() or args.output.exists():
    raise SystemExit("Output must be a new file")
changed = {"web/main.js", "web/style.css", "web/index.html"}
with ZipFile(args.r5) as base, ZipFile(args.output, "x", compression=ZIP_DEFLATED, compresslevel=9) as out:
    assert changed <= set(base.namelist())
    for entry in base.infolist():
        payload = (root / entry.filename).read_bytes() if entry.filename in changed else base.read(entry)
        out.writestr(entry, payload)
with ZipFile(args.r5) as base, ZipFile(args.output) as out:
    assert out.testzip() is None
    assert set(base.namelist()) == set(out.namelist())
    assert all(base.read(name) == out.read(name) for name in base.namelist() if name not in changed)
print(hashlib.sha256(args.output.read_bytes()).hexdigest(), args.output)
