#!/usr/bin/env python3
"""Local path/link checker for the agent governance surface.

Scans rules, skills (excluding vendored book-to-skill), roles, teams, AGENTS.md,
and templates for:
  - backticked repository-relative paths that do not exist;
  - relative markdown links whose targets do not exist (fenced code skipped).

`--self-test` plants both classes and asserts red, then clean green.
"""

import argparse
import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
PATH_PREFIXES = (".agents/", ".opencode/", "scripts/", "docs/", "tests/", "crates/", "schemas/", "vendor/", "tools/")
PATHISH = re.compile(r"^(?:\.agents|\.opencode|scripts|docs|tests|examples|cmake)/[^ <>\*]+$")
BACKTICK = re.compile(r"`([^`\n]+)`")
LINK = re.compile(r"\]\(([^)]+)\)")
# .agents/mcp.local.json is the local overlay (gitignored; example is committed).
ALLOW_MISSING = {".agents/mcp.local.json"}


def _files(root):
    root = pathlib.Path(root)
    out = []
    for rel in (".agents/AGENTS.md",):
        p = root / rel
        if p.is_file():
            out.append(p)
    for sub in (".agents/rules", ".agents/skills", ".agents/agents", ".agents/teams", ".agents/templates"):
        base = root / sub
        if not base.is_dir():
            continue
        for p in sorted(base.rglob("*.md")):
            if "book-to-skill" in p.parts:
                continue
            out.append(p)
    return out


def _strip_fences(text):
    lines = []
    fenced = False
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("```") or stripped.startswith("~~~"):
            fenced = not fenced
            lines.append("")
            continue
        lines.append("" if fenced else line)
    return "\n".join(lines)


def _valid_path_token(token):
    if not PATHISH.match(token):
        return False
    if any(ch in token for ch in ("<", ">", "*", "...", "{", "}", "|", "$")):
        return False
    return True


def scan(root):
    root = pathlib.Path(root)
    bad = []
    for p in _files(root):
        text = p.read_text(encoding="utf-8", errors="ignore")
        rel = p.relative_to(root).as_posix()
        for i, line in enumerate(text.splitlines(), 1):
            for m in BACKTICK.finditer(line):
                token = m.group(1).strip().rstrip(".,;:")
                if token in ALLOW_MISSING or not _valid_path_token(token):
                    continue
                if not (root / token).exists():
                    bad.append("%s:%d: missing backticked path `%s`" % (rel, i, token))
        plain = _strip_fences(text)
        for m in LINK.finditer(plain):
            target = m.group(1).split("#", 1)[0]
            if not target or target.startswith(("http://", "https://", "mailto:", "/")):
                continue
            if any(ch in target for ch in ("<", "*", "...")):
                continue
            if target.endswith(".md") and "xxx" in target:
                continue
            if not (p.parent / target).resolve().exists():
                bad.append("%s: broken relative link `%s`" % (rel, target))
    return sorted(set(bad))


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-agents-links-") as tmp:
        t = pathlib.Path(tmp)
        (t / ".agents/skills/demo").mkdir(parents=True)
        (t / ".agents/skills/demo/SKILL.md").write_text(
            "See `scripts/missing.sh` and [x](../../missing.md).\n", encoding="utf-8")
        bad = scan(t)
        if len(bad) < 2:
            print("check-agents-links self-test FAIL: planted path/link not both caught: %s" % bad)
            return 1
        (t / ".agents/skills/demo/SKILL.md").write_text(
            "See `scripts/ok.sh` and [x](../../../ok.md).\n", encoding="utf-8")
        (t / "scripts").mkdir()
        (t / "scripts/ok.sh").write_text("#!/bin/sh\n", encoding="utf-8")
        (t / "ok.md").write_text("# ok\n", encoding="utf-8")
        if scan(t):
            print("check-agents-links self-test FAIL: clean tree rejected: %s" % scan(t))
            return 1
        print("check-agents-links self-test ok: missing path/link red, clean green")
        return 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=str(ROOT))
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    bad = scan(args.root)
    if bad:
        print("check-agents-links: %d finding(s)" % len(bad))
        for item in bad[:80]:
            print("  " + item)
        return 1
    print("check-agents-links: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
