#!/usr/bin/env python3
"""Lint repository shell/python scripts: bash -n, ast.parse."""
import ast, glob, pathlib, subprocess, sys
ROOT = pathlib.Path(__file__).resolve().parent.parent

def main():
    fails = []
    roots = [ROOT / "polyorch.sh", ROOT / "bootstrap.sh"]
    roots = [p for p in roots if p.is_file()]
    for p in sorted(list((ROOT / "scripts").rglob("*.sh")) + list((ROOT / "scripts/hooks").glob("*")) + roots):
        if p.is_file():
            r = subprocess.run(["bash", "-n", str(p)], capture_output=True, text=True)
            if r.returncode != 0:
                fails.append(f"bash -n {p}: {r.stderr.strip()}")
    for p in sorted((ROOT / "scripts").rglob("*.py")):
        try:
            ast.parse(p.read_text(encoding="utf-8"), filename=str(p))
        except SyntaxError as e:
            fails.append(f"ast.parse {p}: {e}")
    if fails:
        print("\n".join(fails)); return 1
    print("scripts-lint: ok")
    return 0

if __name__ == "__main__":
    sys.exit(main())
