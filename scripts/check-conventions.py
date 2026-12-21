#!/usr/bin/env python3
"""Governance convention checks C1/C2/C5/C6 (replaces old scripts/gate.sh)."""
import argparse
import hashlib
import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
BRAND_BAD = re.compile(r"Polyorch|polyOrch|POLYORCH([^A-Z_]|$)")
SIBLING = re.compile(r"visiaengine", re.I)
WHITEPAPER_STRINGS = (
    "A scalable build orchestrator for polyglot monorepos.",
    "Adapter-based integration for heterogeneous build systems, environments, and package managers.",
    "\u9762\u5411\u591a\u8bed\u8a00 monorepo \u7684\u53ef\u6269\u5c55\u6784\u5efa\u7f16\u6392\u5668\u3002",
    "Frozen v1.0 record",
)


def c1(root):
    bad = []
    targets = []
    docs = root / "docs"
    if docs.is_dir():
        targets.extend(sorted(docs.rglob("*.md")))
    for rel in ("README.md", "SKILL.md"):
        p = root / rel
        if p.is_file():
            targets.append(p)
    for p in targets:
        text = p.read_text(encoding="utf-8", errors="ignore")
        for i, line in enumerate(text.splitlines(), 1):
            if BRAND_BAD.search(line):
                bad.append("%s:%d brand casing" % (p.relative_to(root), i))
    return bad


def c2(root):
    bad = []
    wp = root / "docs/whitepaper.md"
    if not wp.is_file():
        return ["docs/whitepaper.md missing"]
    text = wp.read_text(encoding="utf-8", errors="ignore")
    for s in WHITEPAPER_STRINGS:
        if s not in text:
            bad.append("whitepaper missing anchor string: %s" % s[:40])
    docs = root / "docs"
    allowed = {"README.md", "whitepaper.md", "architecture.md", "tutorials.md"}
    actual = {p.name for p in docs.glob("*.md")}
    for stray in sorted(actual - allowed):
        bad.append("stray doc at docs/ root: %s" % stray)
    derived = docs / "derived"
    if not derived.is_dir() or not list(derived.glob("*.md")):
        bad.append("docs/derived has no markdown docs")
    if not (docs / "modules/00-overview.md").is_file():
        bad.append("docs/modules/00-overview.md missing")
    return bad


def c5(root):
    base = root / "docs/reference/xmake-skills"
    manifest = base / "XMAKE-MANIFEST.sha256"
    if not manifest.is_file():
        return ["xmake-skills manifest missing"]
    bad = []
    for line in manifest.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        digest, rel = line.split("  ", 1)
        p = base / rel
        if not p.is_file():
            bad.append("MISSING " + rel)
        elif hashlib.sha256(p.read_bytes()).hexdigest() != digest:
            bad.append("MODIFIED " + rel)
    return bad


def c6(root):
    bad = []
    scans = [root / "docs", root / ".agents"]
    for base in scans:
        if base.is_dir():
            for p in sorted(base.rglob("*")):
                if p.is_file() and p.suffix in (".md", ".py", ".sh", ".json", ".toml", ".yml", ".yaml", ".txt"):
                    text = p.read_text(encoding="utf-8", errors="ignore")
                    if SIBLING.search(text):
                        bad.append("%s cross-project name leak" % p.relative_to(root))
    for rel in ("AGENTS.md", "README.md", "README_zh.md", "SKILL.md"):
        p = root / rel
        if p.is_file() and SIBLING.search(p.read_text(encoding="utf-8", errors="ignore")):
            bad.append("%s cross-project name leak" % rel)
    return bad


def scan(root):
    return c1(root) + c2(root) + c5(root) + c6(root)


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-conv-") as tmp:
        t = pathlib.Path(tmp)
        (t / "docs/derived").mkdir(parents=True)
        (t / "docs/modules").mkdir(parents=True)
        (t / "docs/reference/xmake-skills").mkdir(parents=True)
        wp = t / "docs/whitepaper.md"
        wp.write_text("\n".join(WHITEPAPER_STRINGS) + "\n", encoding="utf-8")
        (t / "docs/modules/00-overview.md").write_text("ok\n", encoding="utf-8")
        (t / "docs/derived/a.md").write_text("ok\n", encoding="utf-8")
        (t / "docs/README.md").write_text("ok\n", encoding="utf-8")
        skill = t / "docs/reference/xmake-skills/x.md"
        skill.write_text("vendored\n", encoding="utf-8")
        digest = hashlib.sha256(skill.read_bytes()).hexdigest()
        (t / "docs/reference/xmake-skills/XMAKE-MANIFEST.sha256").write_text(
            "%s  x.md\n" % digest, encoding="utf-8")
        if scan(t):
            print("check-conventions self-test FAIL: clean fixture rejected: %s" % scan(t))
            return 1
        (t / "docs/README.md").write_text("Polyorch typo\n", encoding="utf-8")
        if not c1(t):
            print("check-conventions self-test FAIL: planted brand violation not caught")
            return 1
        (t / "docs/README.md").write_text("ok\n", encoding="utf-8")
        skill.write_text("modified\n", encoding="utf-8")
        if not c5(t):
            print("check-conventions self-test FAIL: planted vendored drift not caught")
            return 1
        skill.write_text("vendored\n", encoding="utf-8")
        wp.write_text("missing all anchors\n", encoding="utf-8")
        if not c2(t):
            print("check-conventions self-test FAIL: planted C2 whitepaper violation not caught")
            return 1
        wp.write_text("\n".join(WHITEPAPER_STRINGS) + "\n", encoding="utf-8")
        (t / "docs/derived/a.md").write_text("leaks VisiaEngine here\n", encoding="utf-8")
        if not c6(t):
            print("check-conventions self-test FAIL: planted C6 cross-project leak not caught")
            return 1
        print("check-conventions self-test ok: clean green, planted C1/C2/C5/C6 violation red")
        return 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    bad = scan(ROOT)
    if bad:
        print("check-conventions: %d finding(s)" % len(bad))
        for b in bad[:60]:
            print("  " + b)
        return 1
    print("check-conventions: ok (C1/C2/C5/C6)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
