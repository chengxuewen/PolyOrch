#!/usr/bin/env python3
"""T0B-2 diagnostic registry/CLI/version contract freeze checks + generated docs."""
import argparse
import hashlib
import json
import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
AREA = re.compile(r"^POLYORCH_(CONFIG|LOCK|FROZEN|TOOL|PLATFORM|ADAPTER|PROVIDER|TASK|PROVENANCE|RELEASE|USAGE|INTERNAL)_[A-Z0-9_]+$")
CODE_RE = re.compile(r'"(POLYORCH_[A-Z0-9_]+)"')
DOC_DIAG = pathlib.Path("docs/governance/diagnostics-registry.md")
DOC_CONTRACT = pathlib.Path("docs/governance/contract-freeze.md")
CONTRACT_GOLDEN = pathlib.Path("tests/golden/contract-freeze.json")
COVERAGE_GOLDEN = pathlib.Path("tests/golden/diagnostic-coverage.json")


def load_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def registry_checks(root):
    bad = []
    reg = load_json(root / "schemas/diagnostics.json")
    if reg.get("schemaVersion") != 1:
        bad.append("diagnostics registry schemaVersion must be 1")
    codes = reg.get("codes", [])
    seen = set()
    for entry in codes:
        code = entry.get("code", "")
        if code in seen:
            bad.append("duplicate diagnostic code %s" % code)
        seen.add(code)
        if not AREA.match(code):
            bad.append("bad code format %s" % code)
        elif entry.get("area") != code.split("_")[1]:
            bad.append("code area mismatch %s" % code)
        for field in ("summary", "explanation", "help"):
            if not entry.get(field):
                bad.append("%s missing %s" % (code, field))
        if entry.get("severity") not in ("error", "warning", "note", "help"):
            bad.append("%s bad severity" % code)
    # golden coverage manifest must list every code exactly
    cp = root / COVERAGE_GOLDEN
    if not cp.is_file():
        bad.append("missing %s" % COVERAGE_GOLDEN)
    else:
        cov = load_json(cp)
        listed = {c["code"]: c for c in cov.get("codes", [])}
        if set(listed) != seen:
            bad.append("diagnostic coverage manifest out of sync with registry")
        else:
            for entry in codes:
                c = listed[entry["code"]]
                if c.get("severity") != entry["severity"] or c.get("area") != entry["area"]:
                    bad.append("coverage manifest mismatch for %s" % entry["code"])
    return bad, reg, seen


def contract_checks(root):
    bad = []
    p = root / CONTRACT_GOLDEN
    if not p.is_file():
        return ["missing %s" % CONTRACT_GOLDEN], None
    data = load_json(p)
    for key in ("contractVersions", "selectors", "commands", "flags", "diagnosticObject"):
        if key not in data:
            bad.append("contract golden missing %s" % key)
    # cross-check schema const versions
    poly = load_json(root / "schemas/polyorch.schema.json")
    if poly["properties"]["workspace"]["properties"]["schema"].get("const") != data["contractVersions"]["configSchema"]:
        bad.append("config schema version drift")
    lock = load_json(root / "schemas/polyorch-lock.schema.json")
    if lock["properties"]["schemaVersion"].get("const") != data["contractVersions"]["lockSchema"]:
        bad.append("lock schema version drift")
    machine = data["contractVersions"]["machineSchema"]
    qdoc = load_json(root / "schemas/query.schema.json")
    for variant in qdoc.get("oneOf", []):
        if variant.get("properties", {}).get("schemaVersion", {}).get("const") != machine:
            bad.append("query schema version drift")
    edoc = load_json(root / "schemas/events.schema.json")
    for variant in edoc.get("oneOf", []):
        if variant.get("properties", {}).get("schemaVersion", {}).get("const") != machine:
            bad.append("events schema version drift")
    reg = load_json(root / "schemas/diagnostics.json")
    if reg.get("schemaVersion") != machine:
        bad.append("diagnostics registry version drift")
    prov = load_json(root / "schemas/provenance.schema.json")
    if prov["properties"]["schemaVersion"].get("const") != data["contractVersions"]["provenanceSchema"]:
        bad.append("provenance schema version drift")
    return bad, data


def adhoc_scan(root):
    bad = []
    reg = load_json(root / "schemas/diagnostics.json")
    codes = {e["code"] for e in reg["codes"]}
    crates = root / "crates"
    if crates.is_dir():
        for f in sorted(crates.rglob("*.rs")):
            text = f.read_text(encoding="utf-8", errors="ignore")
            for m in CODE_RE.finditer(text):
                if m.group(1) not in codes:
                    bad.append("ad-hoc diagnostic code %s in %s" % (m.group(1), f.relative_to(root)))
    return bad


def render_docs(reg, contract):
    lines = ["# Diagnostic Registry", "", "> Generated from `schemas/diagnostics.json` by `scripts/ci/check-diagnostics.py --write`. Do not hand-edit.", "",
             "Registry schemaVersion: 1; entries: %d." % len(reg["codes"]), "",
             "| Code | Severity | Area | Summary | Help |", "|---|---|---|---|---|"]
    for e in sorted(reg["codes"], key=lambda x: x["code"]):
        lines.append("| `%s` | %s | %s | %s | %s |" % (
            e["code"], e["severity"], e["area"], e["summary"].replace("|", "/"), e["help"].replace("|", "/")))
    c = ["# Contract Version and CLI Tables", "", "> Generated from `tests/golden/contract-freeze.json` by `scripts/ci/check-diagnostics.py --write`. Do not hand-edit.", "",
         "## Contract Versions", "", "| Contract | Version |", "|---|---|"]
    for k, v in contract["contractVersions"].items():
        c.append("| `%s` | `%s` |" % (k, v))
    c += ["", "## Selectors", "", "```text", contract["selectors"], "```", "", "## Commands", "", "```text"]
    for k in sorted(contract["commands"]):
        c.append("%s: %s" % (k, contract["commands"][k]))
    c += ["```", "", "## Flags", "", "| Flag | Phase | Meaning |", "|---|---|---|"]
    for f in contract["flags"]:
        c.append("| `%s` | %s | %s |" % (f["flag"], f["phase"], f["meaning"]))
    c += ["", "## Diagnostic Object", "", "```json", json.dumps(contract["diagnosticObject"], sort_keys=True), "```", ""]
    return "\n".join(lines) + "\n", "\n".join(c) + "\n"


def scan(root):
    bad, reg, codes = registry_checks(root)
    cb, contract = contract_checks(root)
    bad += cb
    bad += adhoc_scan(root)
    if contract is not None:
        diag_doc, contract_doc = render_docs(reg, contract)
        for rel, expected in ((DOC_DIAG, diag_doc), (DOC_CONTRACT, contract_doc)):
            p = root / rel
            if not p.is_file():
                bad.append("missing generated doc %s (run --write)" % rel)
            elif p.read_text(encoding="utf-8") != expected:
                bad.append("%s stale (run --write)" % rel)
    return bad


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-diag-") as tmp:
        t = pathlib.Path(tmp)
        (t / "schemas").mkdir()
        # minimal fixture reused from real repo golden schema expectations
        reg = {"schemaVersion": 1, "codes": [{
            "code": "POLYORCH_CONFIG_UNKNOWN_KEY", "severity": "error", "area": "CONFIG",
            "summary": "x", "explanation": "x", "help": "x"}]}
        (t / "schemas/diagnostics.json").write_text(json.dumps(reg), encoding="utf-8")
        (t / "tests/golden").mkdir(parents=True)
        (t / COVERAGE_GOLDEN).write_text(json.dumps({"codes": [{"code": "POLYORCH_CONFIG_UNKNOWN_KEY", "severity": "error", "area": "CONFIG"}]}), encoding="utf-8")
        (t / "docs/governance").mkdir(parents=True)
        (t / "crates/x/src").mkdir(parents=True)
        (t / "crates/x/src/lib.rs").write_text('let c = "POLYORCH_CONFIG_UNKNOWN_KEY";\n', encoding="utf-8")
        bad, _, _ = registry_checks(t)
        if bad:
            print("check-diagnostics self-test FAIL: clean registry rejected: %s" % bad)
            return 1
        (t / "crates/x/src/lib.rs").write_text('let c = "POLYORCH_CONFIG_ADHOC";\n', encoding="utf-8")
        if not adhoc_scan(t):
            print("check-diagnostics self-test FAIL: ad-hoc code not caught")
            return 1
        (t / "crates/x/src/lib.rs").write_text("", encoding="utf-8")
        reg["codes"][0]["help"] = ""
        (t / "schemas/diagnostics.json").write_text(json.dumps(reg), encoding="utf-8")
        if not registry_checks(t)[0]:
            print("check-diagnostics self-test FAIL: missing help not caught")
            return 1
        print("check-diagnostics self-test ok: ad-hoc/missing-help red, clean green")
        return 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--write", action="store_true")
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    if args.write:
        reg = load_json(ROOT / "schemas/diagnostics.json")
        contract = load_json(ROOT / CONTRACT_GOLDEN)
        cov = {"schemaVersion": 1, "codes": [
            {"code": e["code"], "severity": e["severity"], "area": e["area"]}
            for e in sorted(reg["codes"], key=lambda x: x["code"])]}
        (ROOT / COVERAGE_GOLDEN).write_text(json.dumps(cov, indent=2, sort_keys=True) + "\n", encoding="utf-8")
        diag_doc, contract_doc = render_docs(reg, contract)
        (ROOT / DOC_DIAG).write_text(diag_doc, encoding="utf-8")
        (ROOT / DOC_CONTRACT).write_text(contract_doc, encoding="utf-8")
        print("wrote %s, %s, %s" % (COVERAGE_GOLDEN, DOC_DIAG, DOC_CONTRACT))
        return 0
    bad = scan(ROOT)
    if bad:
        print("check-diagnostics: %d finding(s)" % len(bad))
        for b in bad[:40]:
            print("  " + b)
        return 1
    print("check-diagnostics: ok (%d codes, contract tables/docs fresh, no ad-hoc codes)" % len(load_json(ROOT / "schemas/diagnostics.json")["codes"]))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
