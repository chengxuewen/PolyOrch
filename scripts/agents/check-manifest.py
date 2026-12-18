#!/usr/bin/env python3
"""PolyOrch manifest single-source: CMakeLists.txt project version is present and consistent."""
import pathlib, re, sys
ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
text = (ROOT / "CMakeLists.txt").read_text(encoding="utf-8")
matches = re.findall(r"project\(\s*PolyOrch\s+VERSION\s+([0-9]+\.[0-9]+\.[0-9]+[^)\s]*)", text)
if not matches:
    print("check-manifest: FAIL CMakeLists.txt project(PolyOrch VERSION ...) missing"); sys.exit(1)
if len(matches) > 1:
    print("check-manifest: FAIL multiple project(PolyOrch VERSION ...) declarations: %s" % matches); sys.exit(1)
v = matches[0]
# The embed sentinel must expose the project version variable, not a literal copy.
if 'INTERFACE_POLYORCH_VERSION "${PROJECT_VERSION}"' not in text:
    print("check-manifest: FAIL sentinel does not expose ${PROJECT_VERSION}"); sys.exit(1)
print("check-manifest: ok (PolyOrch version %s)" % v)
