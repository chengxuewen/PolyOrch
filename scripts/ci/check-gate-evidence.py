#!/usr/bin/env python3
"""Validate the PLAN §14.4 gate evidence ledger against §12 task checklists."""
import argparse
import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
PLAN_REL = pathlib.Path("docs/plans/next-gen-orchestrator/PLAN.md")
REQUIRED_FIELDS = (
    "Gate", "Commit", "Commands", "Result", "Negative proofs", "Artifacts", "Review", "Open items",
)
EMPTY_VALUES = {"", "-", "\u2014", "none pending", "tbd", "todo"}


def norm_gate(text):
    m = re.search(r"\bG\d+[a-z0-9]*\b", text)
    return m.group(0) if m else None


def parse_required_tasks(plan_text):
    out = {}
    current = None
    for line in plan_text.splitlines():
        if line.startswith("### 12.") and "(Gate " in line:
            m = re.search(r"\(Gate (G[0-9A-Za-z]+)", line)
            current = m.group(1) if m else None
            if current:
                out.setdefault(current, [])
        elif line.startswith("### ") or line.startswith("## "):
            current = None
        elif current and line.startswith("| **T"):
            m = re.match(r"\|\s*\*\*(T[0-9A-Za-z-]+)\*\*", line)
            if m:
                out[current].append(m.group(1))
    return out


def parse_status_ledger(plan_text):
    m = re.search(r"### 12\.10[^\n]*\n(.*?)(?=\n## )", plan_text, re.S)
    if not m:
        return {}
    out = {}
    for line in m.group(1).splitlines():
        mm = re.match(r"^- \[([ xX])\]\s+(T[0-9A-Za-z-]+)", line)
        if mm:
            out[mm.group(2)] = mm.group(1).lower() == "x"
    return out


def parse_ledger(plan_text):
    m = re.search(r"### 14\.4[^\n]*\n(.*?)(?=\n## 15\.)", plan_text, re.S)
    if not m:
        return None
    rows = []
    in_table = False
    for line in m.group(1).splitlines():
        if line.startswith("|---"):
            in_table = True
            continue
        if in_table and line.startswith("|"):
            cols = [c.strip() for c in line.strip().strip("|").split("|")]
            if len(cols) >= 3:
                rows.append((cols[0], cols[1], cols[2]))
        elif in_table and not line.strip():
            in_table = False
    return rows


def parse_record(cell):
    fields = {}
    for part in re.split(r"<br\s*/?>", cell):
        if ":" not in part:
            continue
        k, v = part.split(":", 1)
        fields[k.strip()] = v.strip()
    return fields


def validate_plan(plan_text):
    bad = []
    req = parse_required_tasks(plan_text)
    if not req:
        return ["could not parse any gate task checklist from §12"]
    status = parse_status_ledger(plan_text)
    rows = parse_ledger(plan_text)
    if rows is None:
        return ["could not parse §14.4 gate evidence ledger"]
    seen = {}
    for label, state, cell in rows:
        g = norm_gate(label)
        if not g:
            continue
        seen[g] = state
        if state == "pending":
            if cell not in ("\u2014", "-", ""):
                bad.append("%s: pending row has unexpected evidence cell" % g)
            continue
        if state != "passed":
            bad.append("%s: unknown gate status %r" % (g, state))
            continue
        fields = parse_record(cell)
        for key in REQUIRED_FIELDS:
            val = fields.get(key, "")
            if not val or val.lower() in EMPTY_VALUES:
                bad.append("%s: passed record missing non-empty %s" % (g, key))
        gate_field = fields.get("Gate", "")
        if gate_field and norm_gate(gate_field) != g:
            bad.append("%s: Gate field %r does not match row" % (g, gate_field))
        commit = fields.get("Commit", "")
        if commit and not re.fullmatch(r"[0-9a-f]{7,40}", commit):
            bad.append("%s: Commit must be 7-40 lowercase hex, got %r" % (g, commit))
        proofs = fields.get("Negative proofs", "")
        if proofs and (proofs.count("->") < 2 or not re.search(r"red|fail", proofs, re.I)):
            bad.append("%s: Negative proofs must record leg -> planted violation -> red proof" % g)
        artifacts = fields.get("Artifacts", "")
        if artifacts and not re.search(r"sha256:|CI|\.json|\.txt|checksum|artifact|commit", artifacts, re.I):
            bad.append("%s: Artifacts must reference checksum/CI/artifact evidence" % g)
        for task in req.get(g, []):
            if task not in status:
                bad.append("%s: required task %s missing from §12.10 status ledger" % (g, task))
            elif not status[task]:
                bad.append("%s: required task %s not checked complete" % (g, task))
    for g in req:
        if g not in seen:
            bad.append("gate %s missing from §14.4 ledger" % g)
    # every ledger gate must appear in the §14.2 normative checklist block
    m = re.search(r"### 14\.2[^\n]*\n(.*?)(?=\n### 14\.3)", plan_text, re.S)
    checklist = m.group(1) if m else ""
    check_gates = {norm_gate(x) for x in re.findall(r"^- \*\*(G[0-9A-Za-z]+)", checklist, re.M)}
    for g in req:
        if g not in check_gates:
            bad.append("gate %s missing from §14.2 gate checklist" % g)
    return bad


def self_test():
    base = (
        "# Plan\n\n### 12.1 Phase 0a (Gate G0a)\n\n"
        "| **T0A-1** x | a |\n| **T0A-2** y | b |\n\n"
        "### 12.10 Task status ledger\n\n- [x] T0A-1\n- [x] T0A-2\n\n"
        "### 14.2 Gate checklists\n\n- **G0a:** T0A-1..2 complete.\n\n"
        "### 14.3 Traceability\n\nnone\n\n"
        "### 14.4 Gate evidence ledger\n\n"
        "| Gate | Status | Evidence record (complete at gate close) |\n|---|---|---|\n"
        "| G0a | %s | %s |\n\n## 15. Execution\n"
    )
    pending = base % ("pending", "\u2014")
    if validate_plan(pending):
        print("check-gate-evidence self-test FAIL: pending ledger rejected: %s" % validate_plan(pending))
        return 1
    bad_rec = base % ("passed", "Gate: G0a<br>Commit: 1234567")
    if not validate_plan(bad_rec):
        print("check-gate-evidence self-test FAIL: incomplete passed record accepted")
        return 1
    good_cell = (
        "Gate: G0a<br>Commit: 1234567<br>Commands: bash scripts/check.sh --strict<br>"
        "Result: pass<br>Negative proofs: leg -> planted violation -> red<br>"
        "Artifacts: checksum sha256:abc / CI run 1<br>Review: PASS<br>Open items: none"
    )
    good = base % ("passed", good_cell)
    if validate_plan(good):
        print("check-gate-evidence self-test FAIL: complete record rejected: %s" % validate_plan(good))
        return 1
    unchecked = good.replace("- [x] T0A-2", "- [ ] T0A-2")
    if not validate_plan(unchecked):
        print("check-gate-evidence self-test FAIL: unchecked required task accepted")
        return 1
    weak = good.replace("leg -> planted violation -> red", "leg -> red")
    if not validate_plan(weak):
        print("check-gate-evidence self-test FAIL: weak negative proof accepted")
        return 1
    weak_art = good.replace("Artifacts: checksum sha256:abc / CI run 1", "Artifacts: n/a")
    if not validate_plan(weak_art):
        print("check-gate-evidence self-test FAIL: missing artifact evidence accepted")
        return 1
    print("check-gate-evidence self-test ok: incomplete/unchecked/weak-proof/artifacts red, complete/pending green")
    return 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--plan", default=str(ROOT / PLAN_REL))
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    plan = pathlib.Path(args.plan)
    if not plan.is_file():
        print("check-gate-evidence: missing plan %s" % plan)
        return 1
    bad = validate_plan(plan.read_text(encoding="utf-8"))
    if bad:
        print("check-gate-evidence: %d finding(s)" % len(bad))
        for b in bad:
            print("  " + b)
        return 1
    print("check-gate-evidence: ok (pending gate ledger parses; no invalid passed records)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
