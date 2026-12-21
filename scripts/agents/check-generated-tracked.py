#!/usr/bin/env python3
"""Generated host files exist and are not silently ignored (C7)."""
import pathlib, subprocess, sys
ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
paths = ["CONSTRAINTS.md", "SKILL.md", ".mcp.json", ".opencode/opencode.json"]
bad = []
for rel in paths:
    p = ROOT / rel
    if not p.exists():
        bad.append(f"missing generated file: {rel}")
        continue
    r = subprocess.run(["git", "-C", str(ROOT), "check-ignore", "-q", "--", rel])
    if r.returncode == 0:
        bad.append(f"generated file is ignored: {rel}")
    t = subprocess.run(["git", "-C", str(ROOT), "ls-files", "--error-unmatch", "--", rel],
                       capture_output=True, text=True)
    if t.returncode != 0:
        bad.append(f"generated file is untracked: {rel}")
if bad:
    print("\n".join(bad)); sys.exit(1)
print("check-generated-tracked: ok (%d generated files)" % len(paths))
