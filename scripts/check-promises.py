#!/usr/bin/env python3
"""Summary-doc promise check: cited repo paths exist; no contradictory overclaim.
Adapted from the donor check_promises pattern (self-test included)."""
import re, sys, pathlib
ROOT = pathlib.Path(__file__).resolve().parent.parent
FILES = ("README.md", "docs/architecture.md", "docs/README.md")
PATH = re.compile(r"\b((?:docs|cmake|scripts|tests|examples)/[A-Za-z0-9_./-]+\.(?:md|cmake|sh|py|json|toml|txt|yml|yaml))\b")
CLAIM = re.compile(r"(?i)\b(?:delivered|shipped|available|supported|complete|implemented)\b[^.\n]{0,20}\b(?:planned|in progress|coming soon|pending|roadmap)\b")

def check(root):
    findings = []
    for rel in FILES:
        p = root / rel
        if not p.is_file():
            continue
        text = p.read_text(encoding="utf-8", errors="ignore")
        for m in PATH.finditer(text):
            target = m.group(1)
            if not (root / target).exists():
                findings.append((rel, "dangling", target))
        for i, line in enumerate(text.splitlines(), 1):
            for m in CLAIM.finditer(line):
                findings.append((rel, "overclaim", f"{i}: {m.group(0)}"))
    return findings

def self_test():
    import tempfile
    with tempfile.TemporaryDirectory() as tmp:
        t = pathlib.Path(tmp); (t / "docs").mkdir()
        (t / "README.md").write_text("Feature is delivered, but planned next quarter.\nSee docs/not-there.md.\n", encoding="utf-8")
        kinds = {x[1] for x in check(t)}
        if kinds != {"dangling", "overclaim"}:
            print("check-promises self-test FAIL", kinds); return 1
        print("check-promises self-test ok"); return 0

def main(argv):
    if "--self-test" in argv:
        return self_test()
    bad = check(ROOT)
    if bad:
        for f, k, d in bad:
            print("check-promises: %s [%s] %s" % (f, k, d))
        return 1
    print("check-promises: ok")
    return 0

if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
