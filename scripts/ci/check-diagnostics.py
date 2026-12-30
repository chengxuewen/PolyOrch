#!/usr/bin/env python3
"""T0B-2 diagnostic registry/CLI/version contract freeze checks + generated docs."""
import argparse
import importlib.util
import json
import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
AREA_RE = re.compile(r"^POLYORCH_(CONFIG|LOCK|FROZEN|TOOL|PLATFORM|ADAPTER|PROVIDER|TASK|PROVENANCE|RELEASE|USAGE|INTERNAL|LOCAL|DEVICE)_[A-Z0-9_]+$")
CODE_RE = re.compile(r'"(POLYORCH_(?:CONFIG|LOCK|FROZEN|TOOL|PLATFORM|ADAPTER|PROVIDER|TASK|PROVENANCE|RELEASE|USAGE|INTERNAL|DEVICE)_[A-Z0-9_]+)"')
DOC_DIAG = pathlib.Path("docs/governance/diagnostics-registry.md")
DOC_CONTRACT = pathlib.Path("docs/governance/contract-freeze.md")
CONTRACT_GOLDEN = pathlib.Path("tests/golden/contract-freeze.json")
COVERAGE_GOLDEN = pathlib.Path("tests/golden/diagnostic-coverage.json")
SAMPLES = pathlib.Path("tests/fixtures/diagnostics/sample-objects.json")


def load_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def registry_checks(root):
    bad = []
    reg = load_json(root / "schemas/diagnostics.json")
    if reg.get("schemaVersion") != 1:
        bad.append("diagnostics registry schemaVersion must be 1")
    codes = reg.get("codes", [])
    seen = set()
    helps = set()
    for entry in codes:
        code = entry.get("code", "")
        if code in seen:
            bad.append("duplicate diagnostic code %s" % code)
        seen.add(code)
        if not AREA_RE.match(code):
            bad.append("bad code format %s" % code)
        elif entry.get("area") != code.split("_")[1]:
            bad.append("code area mismatch %s" % code)
        for field in ("summary", "explanation", "help"):
            if not entry.get(field):
                bad.append("%s missing %s" % (code, field))
        helps.add(entry.get("help", ""))
        if entry.get("severity") not in ("error", "warning", "note", "help"):
            bad.append("%s bad severity" % code)
    if len(helps) != len(codes):
        bad.append("diagnostic help text must be distinct per code")
    # sample objects validated against diagnostics schema and cover every code
    sp = root / SAMPLES
    spec = importlib.util.spec_from_file_location("vs", str(root / "scripts/ci/validate-schemas.py"))
    vs = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(vs)
    schema = load_json(root / "schemas/diagnostics.schema.json")
    if not sp.is_file():
        bad.append("missing %s" % SAMPLES)
    else:
        objs = load_json(sp).get("objects", [])
        sample_codes = set()
        for obj in objs:
            sample_codes.add(obj.get("code"))
            for e in vs.validate(obj, schema):
                bad.append("sample diagnostic %s: %s" % (obj.get("code"), e))
        if sample_codes != seen:
            bad.append("sample diagnostic objects out of sync with registry")
    # coverage manifest: every code mapped to a real PLAN task + sample test id
    cp = root / COVERAGE_GOLDEN
    if not cp.is_file():
        bad.append("missing %s" % COVERAGE_GOLDEN)
    else:
        cov = load_json(cp)
        listed = {c["code"]: c for c in cov.get("codes", [])}
        if set(listed) != seen:
            bad.append("diagnostic coverage manifest out of sync with registry")
        else:
            plan = (root / "docs/plans/next-gen-orchestrator/PLAN.md").read_text(encoding="utf-8")
            tasks = set(re.findall(r"\|\s*\*\*(T[0-9A-Z]+-[0-9]+)\*\*", plan))
            for entry in codes:
                c = listed[entry["code"]]
                if c.get("severity") != entry["severity"] or c.get("area") != entry["area"]:
                    bad.append("coverage manifest mismatch for %s" % entry["code"])
                if c.get("ownerTask") not in tasks:
                    bad.append("coverage owner task %r for %s not in PLAN" % (c.get("ownerTask"), entry["code"]))
                if not c.get("test"):
                    bad.append("coverage missing test reference for %s" % entry["code"])
    return bad, reg, seen


def contract_checks(root):
    bad = []
    p = root / CONTRACT_GOLDEN
    if not p.is_file():
        return ["missing %s" % CONTRACT_GOLDEN], None
    data = load_json(p)
    for key in ("contractVersions", "selectors", "commands", "flags", "diagnosticObject", "queryObject", "eventObject"):
        if key not in data:
            bad.append("contract golden missing %s" % key)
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
    # independent version sources
    cargo = (root / "Cargo.toml").read_text(encoding="utf-8")
    m = re.search(r'^version\s*=\s*"([^"]+)"', cargo, re.M)
    if not m or m.group(1) != data["contractVersions"]["cli"]:
        bad.append("CLI version drift vs Cargo.toml")
    qv = (root / "vendor/quickjs/VERSION").read_text(encoding="utf-8").strip()
    if qv != data["contractVersions"]["quickjs"]:
        bad.append("QuickJS version drift vs vendor/quickjs/VERSION")
    tables = load_json(root / "tests/contract/protocol/tables.json")
    if tables.get("protocolVersion") != data["contractVersions"]["externalProtocol"]:
        bad.append("external protocol version drift vs protocol tables.json")
    return bad, data


def adhoc_scan(root):
    bad = []
    reg = load_json(root / "schemas/diagnostics.json")
    codes = {e["code"] for e in reg["codes"]}
    for f in sorted((root / "crates").rglob("*.rs")):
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
    c += ["", "## Diagnostic Object", "", "```json", json.dumps(contract["diagnosticObject"], sort_keys=True), "```",
          "", "## Query Object Golden", "", "```json", json.dumps(contract["queryObject"], sort_keys=True), "```",
          "", "## Event Object Golden", "", "```json", json.dumps(contract["eventObject"], sort_keys=True), "```", ""]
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
    import shutil
    with tempfile.TemporaryDirectory(prefix="polyorch-diag-") as tmp:
        t = pathlib.Path(tmp)
        for rel in ("schemas", "tests/golden", "tests/fixtures/diagnostics", "docs/governance",
                    "docs/plans/next-gen-orchestrator/PLAN.md", "Cargo.toml",
                    "vendor/quickjs/VERSION", "tests/contract/protocol/tables.json",
                    "scripts/ci/validate-schemas.py", "scripts/ci/check-diagnostics.py", "crates"):
            src = ROOT / rel
            dst = t / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            if src.is_dir():
                shutil.copytree(src, dst, dirs_exist_ok=True)
            else:
                shutil.copy2(src, dst)
        if scan(t):
            print("check-diagnostics self-test FAIL: clean copy rejected: %s" % scan(t)[:3])
            return 1
        (t / DOC_DIAG).write_text("stale\n", encoding="utf-8")
        if not scan(t):
            print("check-diagnostics self-test FAIL: stale generated doc not caught")
            return 1
        shutil.copy2(ROOT / DOC_DIAG, t / DOC_DIAG)
        cargo = (t / "Cargo.toml").read_text().replace('version = "0.1.0"', 'version = "9.9.9"', 1)
        (t / "Cargo.toml").write_text(cargo, encoding="utf-8")
        if not scan(t):
            print("check-diagnostics self-test FAIL: CLI version drift not caught")
            return 1
        shutil.copy2(ROOT / "Cargo.toml", t / "Cargo.toml")
        cg = t / CONTRACT_GOLDEN
        orig_cg = cg.read_text()
        cd = json.loads(orig_cg)
        cd["contractVersions"]["configSchema"] = 9
        cg.write_text(json.dumps(cd), encoding="utf-8")
        if not scan(t):
            print("check-diagnostics self-test FAIL: contract golden drift not caught")
            return 1
        cg.write_text(orig_cg, encoding="utf-8")
        f = t / "crates/x.rs"
        f.write_text('let c = "POLYORCH_CONFIG_ADHOC";\n', encoding="utf-8")
        if not scan(t):
            print("check-diagnostics self-test FAIL: ad-hoc code not caught")
            return 1
        f.unlink()
        sp = t / SAMPLES
        d = json.loads(sp.read_text())
        d["objects"].pop()
        sp.write_text(json.dumps(d), encoding="utf-8")
        if not scan(t):
            print("check-diagnostics self-test FAIL: missing sample diagnostic not caught")
            return 1
        print("check-diagnostics self-test ok: stale doc/version/ad-hoc/sample gap red")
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
        OWNER = {"CONFIG": "T1A-1", "LOCK": "T1A-3", "FROZEN": "T1A-3", "TOOL": "T1A-3",
                 "PLATFORM": "T2C-1", "ADAPTER": "T1A-6", "PROVIDER": "T1A-7",
                 "TASK": "T1A-9", "PROVENANCE": "T1A-8", "RELEASE": "T1A-8",
                 "USAGE": "T1A-10", "INTERNAL": "T1A-10", "LOCAL": "T1A-10",
                 "DEVICE": "T1A-6"}
        cov = {"schemaVersion": 1, "codes": [
            {"code": e["code"], "severity": e["severity"], "area": e["area"],
             "ownerTask": OWNER[e["area"]],
             "test": "tests/fixtures/diagnostics/sample-objects.json#%s" % e["code"]}
            for e in sorted(reg["codes"], key=lambda x: x["code"])]}
        (ROOT / COVERAGE_GOLDEN).write_text(json.dumps(cov, indent=2, sort_keys=True) + "\n", encoding="utf-8")
        samples = {"schemaVersion": 1, "objects": [
            {"code": e["code"], "severity": e["severity"], "message": e["summary"], "help": e["help"]}
            for e in sorted(reg["codes"], key=lambda x: x["code"])]}
        (ROOT / SAMPLES).write_text(json.dumps(samples, indent=2) + "\n", encoding="utf-8")
        diag_doc, contract_doc = render_docs(reg, contract)
        (ROOT / DOC_DIAG).write_text(diag_doc, encoding="utf-8")
        (ROOT / DOC_CONTRACT).write_text(contract_doc, encoding="utf-8")
        print("wrote coverage, samples, %s, %s" % (DOC_DIAG, DOC_CONTRACT))
        return 0
    bad = scan(ROOT)
    if bad:
        print("check-diagnostics: %d finding(s)" % len(bad))
        for b in bad[:40]:
            print("  " + b)
        return 1
    print("check-diagnostics: ok (%d codes, coverage/samples/docs/versions fresh, no ad-hoc codes)" % len(load_json(ROOT / "schemas/diagnostics.json")["codes"]))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
