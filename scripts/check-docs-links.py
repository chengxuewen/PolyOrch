#!/usr/bin/env python3
"""Relative docs link checker (C3) with a self-test."""
import pathlib, re, sys, tempfile

def check(root):
    root = pathlib.Path(root)
    bad = []
    docs = root / "docs"
    if not docs.is_dir():
        return bad
    for md in docs.rglob("*.md"):
        for link in re.findall(r"\]\((\./[^)]+\.md)\)", md.read_text(encoding="utf-8", errors="ignore")):
            if not (md.parent / link).resolve().exists():
                bad.append(f"{md.relative_to(root)}: {link}")
    return bad

def self_test():
    with tempfile.TemporaryDirectory() as tmp:
        t = pathlib.Path(tmp); (t / "docs").mkdir()
        (t / "docs/a.md").write_text("[x](./missing.md)\n", encoding="utf-8")
        if not check(t):
            print("check-docs-links self-test: broken link not caught"); return 1
        (t / "docs/a.md").write_text("[x](./b.md)\n", encoding="utf-8")
        (t / "docs/b.md").write_text("# b\n", encoding="utf-8")
        if check(t):
            print("check-docs-links self-test: valid link rejected"); return 1
        print("check-docs-links self-test ok")
        return 0

def main(argv):
    root = pathlib.Path(__file__).resolve().parent.parent
    if "--self-test" in argv:
        return self_test()
    bad = check(root)
    if bad:
        print("\n".join(bad)); return 1
    print("check-docs-links: ok")
    return 0

if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
