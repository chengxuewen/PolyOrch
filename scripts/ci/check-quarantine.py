#!/usr/bin/env python3
"""Validate tracked tests/quarantine.toml and disallow quarantined tests as gate evidence."""
import argparse
import datetime
import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
PLAN_REL = pathlib.Path("docs/plans/next-gen-orchestrator/PLAN.md")


def parse_quarantine(path):
    entries = []
    cur = None
    for i, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if line == "[[quarantine]]":
            if cur is not None:
                entries.append(cur)
            cur = {"_line": i}
            continue
        m = re.match(r'^([a-zA-Z0-9_-]+)\s*=\s*"([^"]*)"\s*$', line)
        if not m or cur is None:
            raise ValueError("line %d: expected key = \"value\" under [[quarantine]]" % i)
        cur[m.group(1)] = m.group(2)
    if cur is not None:
        entries.append(cur)
    return entries


def gate_evidence_cells(plan_text):
    m = re.search(r"### 14\.4[^\n]*\n(.*?)(?=\n## 15\.)", plan_text, re.S)
    if not m or "| Gate | Status | Evidence record" not in m.group(1):
        return None
    cells = []
    for line in m.group(1).splitlines():
        if line.startswith("|") and not line.startswith("|---") and not line.startswith("| Gate |"):
            cols = [c.strip() for c in line.strip().strip("|").split("|")]
            if len(cols) >= 3 and cols[1] == "passed":
                cells.append(cols[2])
    return cells


def scan(root, today=None):
    today = today or datetime.date.today()
    path = root / "tests/quarantine.toml"
    if not path.is_file():
        return ["tests/quarantine.toml missing"]
    try:
        entries = parse_quarantine(path)
    except ValueError as exc:
        return ["tests/quarantine.toml: %s" % exc]
    bad = []
    used = []
    plan = root / PLAN_REL
    if plan.is_file():
        used = gate_evidence_cells(plan.read_text(encoding="utf-8"))
        if used is None:
            bad.append("PLAN §14.4 gate evidence ledger missing or unparseable (fail closed)")
            used = []
    for e in entries:
        label = e.get("test") or ("entry at line %d" % e["_line"])
        for field in ("test", "ruling", "owner", "expiry"):
            if not e.get(field):
                bad.append("%s: missing %s" % (label, field))
        exp = e.get("expiry")
        if exp:
            try:
                d = datetime.date.fromisoformat(exp)
            except ValueError:
                bad.append("%s: invalid expiry date %s" % (label, exp))
            else:
                if d < today:
                    bad.append("%s: quarantine expired on %s" % (label, exp))
        test = e.get("test")
        if test:
            for cell in used:
                if test in cell:
                    bad.append("%s: quarantined test used as required gate evidence" % test)
    return bad


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-quarantine-") as tmp:
        t = pathlib.Path(tmp)
        (t / "tests").mkdir()
        (t / "docs/plans/next-gen-orchestrator").mkdir(parents=True)
        plan = t / PLAN_REL
        plan.write_text("### 14.4 Gate evidence ledger\n\n| Gate | Status | Evidence record |\n|---|---|---|\n| G0a | pending | — |\n\n## 15. Execution\n", encoding="utf-8")
        q = t / "tests/quarantine.toml"
        q.write_text("[[quarantine]]\ntest = \"t_flaky\"\nruling = \"R1\"\nowner = \"o\"\nexpiry = \"2099-01-01\"\n", encoding="utf-8")
        if scan(t, datetime.date(2026, 12, 21)):
            print("check-quarantine self-test FAIL: valid entry rejected: %s" % scan(t))
            return 1
        q.write_text("[[quarantine]]\ntest = \"t_flaky\"\nowner = \"o\"\nexpiry = \"2000-01-01\"\n", encoding="utf-8")
        bad = scan(t, datetime.date(2026, 12, 21))
        if len(bad) < 2:
            print("check-quarantine self-test FAIL: missing ruling/expired not caught: %s" % bad)
            return 1
        q.write_text("[[quarantine]]\ntest = \"t_flaky\"\nruling = \"R1\"\nowner = \"o\"\nexpiry = \"2099-01-01\"\n", encoding="utf-8")
        plan.write_text("### 14.4 Gate evidence ledger\n\n| Gate | Status | Evidence record |\n|---|---|---|\n| G0a | passed | Gate: G0a<br>Commands: t_flaky |\n\n## 15. Execution\n", encoding="utf-8")
        if not scan(t, datetime.date(2026, 12, 21)):
            print("check-quarantine self-test FAIL: quarantined test as evidence not caught")
            return 1
        plan.write_text("no ledger here\n", encoding="utf-8")
        if not scan(t, datetime.date(2026, 12, 21)):
            print("check-quarantine self-test FAIL: unparseable ledger not caught")
            return 1
        print("check-quarantine self-test ok: missing/expired/evidence-use/ledger red, valid green")
        return 0


def main(argv):
    if "--self-test" in argv:
        return self_test()
    bad = scan(ROOT)
    if bad:
        print("check-quarantine: %d finding(s)" % len(bad))
        for b in bad:
            print("  " + b)
        return 1
    print("check-quarantine: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
