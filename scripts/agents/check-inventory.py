#!/usr/bin/env python3
"""Inventory drift checks for hand-maintained governance docs.

1. AGENTS.md STRUCTURE tree must name every tracked top-level entry.
2. .agents/rules/README.md must list every common/on-demand rule file and
   every language directory, and must not list a rule file that is absent.

`--self-test` plants both drift classes in a temp tree (red), then repairs
them (green).
"""
import argparse, pathlib, re, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent


def git_paths(root):
    r = subprocess.run(["git", "ls-files", "-z"], cwd=str(root), capture_output=True)
    if r.returncode != 0:
        raise RuntimeError("git ls-files failed: %s" % r.stderr.decode("utf-8", "ignore").strip())
    return [p for p in r.stdout.decode("utf-8", "ignore").split("\0") if p]


def _fenced(text):
    return "\n".join(re.findall(r"```[^\n]*\n(.*?)```", text, re.S))


def check_agents_structure(root, tracked_paths):
    path = root / "AGENTS.md"
    if not path.is_file():
        return ["AGENTS.md missing"]
    text = path.read_text(encoding="utf-8", errors="ignore")
    m = re.search(r"^## STRUCTURE\s*$(.*?)(?=^## |\Z)", text, re.M | re.S)
    if not m:
        return ["AGENTS.md lacks a STRUCTURE section"]
    tree = _fenced(m.group(1))
    tops = sorted({rel.split("/", 1)[0] for rel in tracked_paths if rel})
    return ["AGENTS.md STRUCTURE tree omits tracked top-level entry: %s" % t
            for t in tops if not re.search(r"(?<![\w.-])%s(?![\w-])" % re.escape(t), tree)]


def check_rules_readme(root):
    rules = root / ".agents/rules"
    readme = rules / "README.md"
    if not readme.is_file():
        return [".agents/rules/README.md missing"]
    text = readme.read_text(encoding="utf-8", errors="ignore")
    findings = []
    actual = []
    for sub in ("common", "on-demand"):
        base = rules / sub
        if base.is_dir():
            actual.extend(sorted(p.name for p in base.glob("*.md")))
    for name in actual:
        if not re.search(r"(?<![\w.-])%s(?![\w-])" % re.escape(name), text):
            findings.append(".agents/rules/README.md omits rule file: %s" % name)
    for base in sorted(p for p in rules.iterdir() if p.is_dir()) if rules.is_dir() else []:
        if base.name in ("common", "on-demand"):
            continue
        if not re.search(r"(?<![\w.-])%s/?(?![\w-])" % re.escape(base.name), text):
            findings.append(".agents/rules/README.md omits language directory: %s/" % base.name)
    tree = _fenced(text)
    listed = set(re.findall(r"\b([a-z0-9][a-z0-9_-]*\.md)\b", tree))
    known = set(actual)
    for name in sorted(listed):
        if name not in known and name != "xxx.md":
            findings.append(".agents/rules/README.md lists absent rule file: %s" % name)
    return findings


def scan(root, tracked_paths):
    return check_agents_structure(root, tracked_paths) + check_rules_readme(root)


def self_test():
    import tempfile
    with tempfile.TemporaryDirectory(prefix="polyorch-inventory-") as tmp:
        root = pathlib.Path(tmp)
        rules = root / ".agents/rules"
        for sub in ("common", "on-demand", "rust"):
            (rules / sub).mkdir(parents=True)
        (rules / "common/a.md").write_text("# a\n", encoding="utf-8")
        (rules / "common/b.md").write_text("# b\n", encoding="utf-8")
        (rules / "on-demand/d.md").write_text("# d\n", encoding="utf-8")
        (rules / "rust/x.md").write_text("# x\n", encoding="utf-8")
        (rules / "README.md").write_text(
            "```text\ncommon/a.md\n```\nmentions a.md and rust/\n", encoding="utf-8")
        (root / "AGENTS.md").write_text(
            "## STRUCTURE\n\n```text\nrepo/\n├── .agents/\n└── crates/\n```\n\n## NEXT\n",
            encoding="utf-8")
        tracked = [".agents/rules/README.md", "crates/core/src/lib.rs", "newtop/file.txt"]
        bad = scan(root, tracked)
        if not any("STRUCTURE" in x for x in bad) or not any("omits rule file" in x for x in bad):
            print("check-inventory self-test FAIL: planted drift not caught: %s" % bad)
            return 1
        (rules / "README.md").write_text(
            "```text\ncommon/a.md\ncommon/b.md\n```\non-demand/d.md d.md rust/\n",
            encoding="utf-8")
        (root / "AGENTS.md").write_text(
            "## STRUCTURE\n\n```text\nrepo/\n├── .agents/\n├── crates/\n└── newtop/\n```\n\n## NEXT\n",
            encoding="utf-8")
        good = scan(root, tracked)
        if good:
            print("check-inventory self-test FAIL: repaired tree rejected: %s" % good)
            return 1
        print("check-inventory self-test ok: missing structure/rules red, repaired green")
        return 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    try:
        bad = scan(ROOT, git_paths(ROOT))
    except RuntimeError as exc:
        print("check-inventory: %s" % exc)
        return 1
    if bad:
        print("check-inventory: %d finding(s)" % len(bad))
        for item in bad[:80]:
            print("  " + item)
        return 1
    print("check-inventory: ok (AGENTS structure + rules README inventory)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
