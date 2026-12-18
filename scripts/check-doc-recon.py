#!/usr/bin/env python3
"""Documentation stale-copy gate (PolyOrch known-rot census).
Each entry is one observed rot class that must not recur in docs/."""
import pathlib, re, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent

RULES = [
    (r"Cargo\.lock Must Be Committed", "docs", "removed Cargo constraint reappeared"),
    (r"docs/CONTEXT-BUDGET\.md", "docs", "wrong context inventory path (lives under docs/governance/)"),
    (r"five load rules|load rules 1-5", "docs/modules", "stale normative copy from a donor contract"),
    (r"pass=(44|65|68|77)\b", "docs", "historical suite total copied into current docs"),
    (r"Polyorch|polyOrch|POLYORCH([^A-Z_]|$)", "docs", "wrong brand casing"),
]


def scan(root):
    root = pathlib.Path(root)
    bad = []
    for pat, sub, why in RULES:
        base = root / sub
        if not base.exists():
            continue
        rx = re.compile(pat)
        for p in sorted(base.rglob("*.md")):
            for i, line in enumerate(p.read_text(encoding="utf-8", errors="ignore").splitlines(), 1):
                if rx.search(line):
                    bad.append("%s:%d [%s] %s" % (p.relative_to(root), i, why, line.strip()[:120]))
    return bad


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-recon-") as tmp:
        t = pathlib.Path(tmp)
        (t / "docs").mkdir(parents=True)
        (t / "docs/bad.md").write_text("Cargo.lock Must Be Committed\n", encoding="utf-8")
        if not scan(t):
            print("check-doc-recon self-test FAIL: planted rot not caught"); return 1
        (t / "docs/bad.md").write_text("clean sentence\n", encoding="utf-8")
        if scan(t):
            print("check-doc-recon self-test FAIL: clean doc rejected"); return 1
        print("check-doc-recon self-test ok: planted rot red, clean green")
        return 0


def main(argv):
    if "--self-test" in argv:
        return self_test()
    bad = scan(ROOT)
    if bad:
        print("gate-doc-recon: stale/bad copy found:")
        for b in bad[:40]:
            print("  " + b)
        return 1
    print("gate-doc-recon: ok -- no stale normative copies")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
