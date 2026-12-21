#!/usr/bin/env python3
"""Generated host files exist and are not silently ignored (C7)."""
import pathlib, subprocess, sys
ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
paths = ["AGENTS.md", "CONSTRAINTS.md", "SKILL.md", ".mcp.json", ".opencode/opencode.json"]
role_dir = ROOT / ".agents" / "agents"
roles = sorted(p.stem for p in role_dir.glob("*.md")) if role_dir.is_dir() else []
if not roles:
    print("check-generated-tracked: missing role sources under .agents/agents")
    sys.exit(1)
paths.extend(".opencode/agents/%s.md" % role for role in roles)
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
