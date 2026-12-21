#!/usr/bin/env python3
"""Verify the sanitizer compiler version is in the pins.json allowlist."""
import json, pathlib, sys
pins = json.loads(pathlib.Path(__file__).resolve().parent.joinpath("pins.json").read_text(encoding="utf-8"))
ver = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8").strip()
allowed = pins.get("sanitizer", {}).get("allowed_compiler_versions", [])
if ver not in allowed:
    print("check-sanitizer-compiler: %r not in pinned allowlist" % ver, file=sys.stderr)
    sys.exit(1)
print("check-sanitizer-compiler: ok (%s)" % ver)
