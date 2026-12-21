#!/usr/bin/env python3
"""Verify the new-line test-directory convention and tracked quarantine contract."""
import pathlib
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
REQUIRED = ("contract", "fixtures", "negative", "golden")


def scan(root):
    bad = []
    tests = root / "tests"
    if not tests.is_dir():
        return ["tests/ directory missing"]
    for sub in REQUIRED:
        d = tests / sub
        if not d.is_dir():
            bad.append("tests/%s directory missing" % sub)
        elif not [f for f in d.iterdir() if not f.name.startswith(".")]:
            bad.append("tests/%s has no real files (dotfiles do not count)" % sub)
    q = tests / "quarantine.toml"
    if not q.is_file():
        bad.append("tests/quarantine.toml missing")
    return bad


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-layout-") as tmp:
        t = pathlib.Path(tmp)
        (t / "tests").mkdir()
        for sub in REQUIRED:
            (t / "tests" / sub).mkdir()
            (t / "tests" / sub / ".gitkeep").write_text("", encoding="utf-8")
        for sub in REQUIRED:
            (t / "tests" / sub / "README.md").write_text("fixture\n", encoding="utf-8")
        (t / "tests/quarantine.toml").write_text("# empty\n", encoding="utf-8")
        if scan(t):
            print("check-tests-layout self-test FAIL: valid fixture rejected: %s" % scan(t))
            return 1
        (t / "tests/negative/README.md").unlink()
        if not scan(t):
            print("check-tests-layout self-test FAIL: .gitkeep-only dir not caught")
            return 1
        print("check-tests-layout self-test ok: missing/.gitkeep-only red, valid green")
        return 0


def main(argv):
    if "--self-test" in argv:
        return self_test()
    bad = scan(ROOT)
    if bad:
        print("check-tests-layout: %d finding(s)" % len(bad))
        for b in bad:
            print("  " + b)
        return 1
    print("check-tests-layout: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
