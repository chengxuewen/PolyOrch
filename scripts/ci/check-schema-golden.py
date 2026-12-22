#!/usr/bin/env python3
"""T0B-1 schema freeze golden harness.

Validates schemas/fixtures, checks expected-error golden mapping, verifies the
checked-in schema-freeze export (versions, hashes, registry/fixture counts), and
proves planted violations fail.
"""
import argparse
import hashlib
import importlib.util
import json
import pathlib
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
GOLDEN = pathlib.Path("tests/golden/schema-freeze.json")
EXPECT = pathlib.Path("tests/fixtures/schema/expected-errors.json")
STEMS = ("polyorch", "polyorch-lock", "query", "events", "diagnostics", "provenance")


def load_validator(root):
    spec = importlib.util.spec_from_file_location("vs", str(root / "scripts/ci/validate-schemas.py"))
    vs = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(vs)
    return vs


def build_export(root, vs):
    schemas_dir = root / "schemas"
    fixtures = root / "tests/fixtures/schema"
    hashes = {}
    counts = {}
    for stem in STEMS:
        p = schemas_dir / f"{stem}.schema.json"
        hashes[f"{stem}.schema.json"] = hashlib.sha256(p.read_bytes()).hexdigest()
        counts[stem] = {
            "valid": len(list((fixtures / stem / "valid").glob("*.json"))),
            "invalid": len(list((fixtures / stem / "invalid").glob("*.json"))),
        }
    reg = json.loads((schemas_dir / "diagnostics.json").read_text(encoding="utf-8"))
    return {
        "schemaVersion": 1,
        "schemas": hashes,
        "registry": {
            "file": "diagnostics.json",
            "schemaVersion": reg["schemaVersion"],
            "codes": len(reg["codes"]),
            "sha256": hashlib.sha256((schemas_dir / "diagnostics.json").read_bytes()).hexdigest(),
        },
        "fixtures": counts,
        "totalFixtures": sum(v["valid"] + v["invalid"] for v in counts.values()),
        "expectedErrorsSha256": hashlib.sha256((root / EXPECT).read_bytes()).hexdigest(),
        "benchmarkSchemaSha256": hashlib.sha256((root / "tools/bench/protocol.schema.json").read_bytes()).hexdigest(),
    }


def check_expected(root, vs):
    bad = []
    exp_path = root / EXPECT
    if not exp_path.is_file():
        return ["missing expected-errors golden: %s" % EXPECT]
    expected = json.loads(exp_path.read_text(encoding="utf-8"))
    fixtures = root / "tests/fixtures/schema"
    for stem in STEMS:
        schema = json.loads((root / "schemas" / f"{stem}.schema.json").read_text(encoding="utf-8"))
        for f in sorted((fixtures / stem / "invalid").glob("*.json")):
            rel = f.relative_to(fixtures).as_posix()
            if rel not in expected:
                bad.append("expected-errors.json missing %s" % rel)
                continue
            try:
                doc = json.loads(f.read_text(encoding="utf-8"))
            except ValueError:
                continue
            errs = vs.validate(doc, schema)
            if not errs:
                bad.append("%s validated but is in invalid/" % rel)
                continue
            if not any(expected[rel] == e for e in errs):
                bad.append("%s expected %r, got %r" % (rel, expected[rel], errs[0]))
    invalid_files = {"%s/%s" % (stem, f.relative_to(fixtures / stem).as_posix())
                     for stem in STEMS for f in (fixtures / stem / "invalid").glob("*.json")}
    for extra in sorted(set(expected) - invalid_files):
        bad.append("expected-errors.json lists missing fixture %s" % extra)
    return bad


def check_all(root):
    vs = load_validator(root)
    bad = vs.run(root)
    bad += check_expected(root, vs)
    gp = root / GOLDEN
    if not gp.is_file():
        bad.append("missing %s" % GOLDEN)
    else:
        cur = build_export(root, vs)
        if json.loads(gp.read_text(encoding="utf-8")) != cur:
            bad.append("schema-freeze golden drift")
    return bad


def self_test():
    import shutil
    with tempfile.TemporaryDirectory(prefix="polyorch-golden-") as tmp:
        t = pathlib.Path(tmp)
        for rel in ("schemas", "tests/fixtures/schema", "tests/golden/schema-freeze.json",
                    "scripts/ci/validate-schemas.py", "tools/bench/protocol.schema.json"):
            src = ROOT / rel
            dst = t / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            if src.is_dir():
                shutil.copytree(src, dst)
            else:
                shutil.copy2(src, dst)
        if check_all(t):
            print("check-schema-golden self-test FAIL: clean copy rejected: %s" % check_all(t)[:3])
            return 1
        gp = t / GOLDEN
        data = json.loads(gp.read_text())
        data["totalFixtures"] += 1
        gp.write_text(json.dumps(data), encoding="utf-8")
        if not any("golden drift" in x for x in check_all(t)):
            print("check-schema-golden self-test FAIL: stale golden not caught")
            return 1
        shutil.copy2(ROOT / GOLDEN, gp)
        ep = t / EXPECT
        orig = ep.read_text()
        exp = json.loads(orig)
        exp.pop(sorted(exp)[0])
        ep.write_text(json.dumps(exp), encoding="utf-8")
        if not check_all(t):
            print("check-schema-golden self-test FAIL: missing expectation not caught")
            return 1
        ep.write_text(orig, encoding="utf-8")
        ip = t / "tests/fixtures/schema/polyorch/invalid/unknown-key.json"
        ip.write_text('{"workspace":{"name":"acme","schema":1,"polyorch":"0.1"}}', encoding="utf-8")
        if not check_all(t):
            print("check-schema-golden self-test FAIL: invalid fixture that validates not caught")
            return 1
        print("check-schema-golden self-test ok: stale golden/missing expectation/invalid-validates red")
        return 0

def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--write", action="store_true")
    args = ap.parse_args(argv)
    vs = load_validator(ROOT)
    if args.write:
        (ROOT / GOLDEN).write_text(json.dumps(build_export(ROOT, vs), indent=2, sort_keys=True) + "\n", encoding="utf-8")
        print("wrote %s" % GOLDEN)
        return 0
    if args.self_test:
        return self_test()
    bad = check_all(ROOT)
    if bad:
        print("check-schema-golden: %d finding(s)" % len(bad))
        for b in bad[:40]:
            print("  " + b)
        return 1
    current = build_export(ROOT, vs)
    print("check-schema-golden: ok (6 schemas, %d fixtures, exact expected-errors + golden fresh)" % current["totalFixtures"])
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
