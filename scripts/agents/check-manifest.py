#!/usr/bin/env python3
"""PolyOrch manifest single-source: Cargo workspace version is present and consistent."""
import pathlib, re, sys
ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
cargo = ROOT / "Cargo.toml"
if not cargo.is_file():
    print("check-manifest: FAIL Cargo.toml missing")
    sys.exit(1)
text = cargo.read_text(encoding="utf-8")
m = re.search(r'^\[workspace\.package\]\s*(.*?)(?=^\[|\Z)', text, re.M | re.S)
if not m:
    print("check-manifest: FAIL [workspace.package] missing in Cargo.toml")
    sys.exit(1)
vers = re.findall(r'^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+[^"]*)"', m.group(1), re.M)
if len(vers) != 1:
    print("check-manifest: FAIL expected one [workspace.package] version, got %s" % vers)
    sys.exit(1)
if not (ROOT / "Cargo.lock").is_file():
    print("check-manifest: FAIL Cargo.lock missing")
    sys.exit(1)
print("check-manifest: ok (workspace version %s)" % vers[0])
