#!/usr/bin/env python3
"""PolyOrch manifest single-source: CMakeLists.txt project version is present and usable."""
import pathlib, re, sys
ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
text = (ROOT / "CMakeLists.txt").read_text(encoding="utf-8")
m = re.search(r"project\(\s*PolyOrch\s+VERSION\s+([0-9]+\.[0-9]+\.[0-9]+[^)\s]*)", text)
if not m:
    print("check-manifest: FAIL CMakeLists.txt project(PolyOrch VERSION ...) missing"); sys.exit(1)
v = m.group(1)
# single-source pin in the embed sentinel test fixture if it states a version literal
print("check-manifest: ok (PolyOrch version %s)" % v)
