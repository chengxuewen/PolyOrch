#!/usr/bin/env python3
"""Every C/D/PIT citation in `.agents/rules/**/*.md` must resolve to a local
memory heading or the explicit external-provenance allowlist.

`--self-test` plants `PIT-999` in a temp tree (red), then allows it (green).
"""
import argparse, pathlib, re, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
REF = re.compile(r"\b(C\d+|D\d+|PIT-\d+)\b")


def _local_ids(root):
    ids = set()
    conv = root / ".agents/memorys/conventions.md"
    if conv.is_file():
        ids |= {m.group(1) for m in re.finditer(r"(?m)^##\s+(C\d+)\b", conv.read_text(encoding="utf-8", errors="ignore"))}
    pit = root / ".agents/memorys/pitfalls.md"
    if pit.is_file():
        ids |= {m.group(1) for m in re.finditer(r"(?m)^#{2,3}\s+(PIT-\d+)\b", pit.read_text(encoding="utf-8", errors="ignore"))}
    files = []
    ap = root / ".agents/memorys/decisions.md"
    if ap.is_file():
        files.append(ap)
    ad = root / ".agents/memorys/decisions"
    if ad.is_dir():
        files.extend(sorted(p for p in ad.glob("D*-D*.md") if p.is_file()))
    for p in files:
        ids |= {m.group(1) for m in re.finditer(r"(?m)^##\s+(D\d+)\b", p.read_text(encoding="utf-8", errors="ignore"))}
    return ids


def _allow_ids(path):
    if not path or not path.is_file():
        return set()
    out = set()
    for line in path.read_text(encoding="utf-8", errors="ignore").splitlines():
        token = line.split("#", 1)[0].strip()
        if token:
            out.add(token.split()[0])
    return out


def scan(root, allowlist):
    local = _local_ids(root)
    allowed = _allow_ids(allowlist)
    findings = []
    rules = root / ".agents/rules"
    if not rules.is_dir():
        return findings
    for p in sorted(rules.rglob("*.md")):
        for i, line in enumerate(p.read_text(encoding="utf-8", errors="ignore").splitlines(), 1):
            for m in REF.finditer(line):
                ref = m.group(1)
                if ref not in local and ref not in allowed:
                    findings.append("%s:%d: %s" % (p.relative_to(root), i, ref))
    return sorted(set(findings))


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-rulevref-") as tmp:
        t = pathlib.Path(tmp)
        (t / ".agents/rules").mkdir(parents=True)
        (t / ".agents/memorys").mkdir(parents=True)
        (t / ".agents/memorys/conventions.md").write_text("## C0: x\n", encoding="utf-8")
        (t / ".agents/memorys/decisions.md").write_text("## D1: x\n", encoding="utf-8")
        (t / ".agents/memorys/pitfalls.md").write_text("## PIT-1: x\n", encoding="utf-8")
        (t / ".agents/rules/demo.md").write_text("see PIT-999 and C0 and D1\n", encoding="utf-8")
        if not scan(t, None):
            print("rule-ref-lint self-test FAIL: planted PIT-999 not caught"); return 1
        allow = t / "allow.txt"
        allow.write_text("# external\nPIT-999\n", encoding="utf-8")
        if scan(t, allow):
            print("rule-ref-lint self-test FAIL: allowlisted ref still red"); return 1
        print("rule-ref-lint self-test ok: missing ref red, allowlist green")
        return 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=str(ROOT))
    ap.add_argument("--allowlist", default=str(ROOT / "scripts/agents/rule-ref-allowlist.txt"))
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    bad = scan(pathlib.Path(args.root), pathlib.Path(args.allowlist))
    if bad:
        print("RULE-REF: %d finding(s)" % len(bad))
        for b in bad[:80]:
            print("  " + b)
        return 1
    print("rule-ref-lint: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
