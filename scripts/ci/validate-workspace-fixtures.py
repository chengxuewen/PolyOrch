#!/usr/bin/env python3
"""T0B-4 workspace fixture, negative config corpus, and benchmark protocol validation."""
import argparse
import importlib.util
import json
import pathlib
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent


def load_mod(name, path):
    spec = importlib.util.spec_from_file_location(name, str(path))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def scan(root):
    bad = []
    vs = load_mod("vs", root / "scripts/ci/validate-schemas.py")
    doc = load_mod("cde", root / "scripts/ci/check-doc-examples.py")
    schema = json.loads((root / "schemas/polyorch.schema.json").read_text(encoding="utf-8"))
    ws = root / "tests/fixtures/workspace-min"
    toml = ws / "polyorch.toml"
    if not toml.is_file():
        bad.append("workspace-min/polyorch.toml missing")
    else:
        doc_obj = doc.parse_toml(toml.read_text(encoding="utf-8"))
        for e in vs.validate(doc_obj, schema):
            bad.append("workspace-min/polyorch.toml: " + e)
        # referenced files exist
        for rel in ("native/CMakePresets.json", "native/CMakeLists.txt",
                    "crates/host/Cargo.toml", "crates/host/Cargo.lock",
                    "pixi.toml", "pixi.lock", "tools/gen_bindings.js", "idl/schema.idl"):
            if not (ws / rel).is_file():
                bad.append("workspace-min missing %s" % rel)
        try:
            presets = json.loads((ws / "native/CMakePresets.json").read_text(encoding="utf-8"))
            if presets.get("version") != 3 or not presets.get("configurePresets"):
                bad.append("workspace-min CMakePresets.json invalid structure")
        except ValueError as exc:
            bad.append("workspace-min CMakePresets.json invalid JSON: %s" % exc)
    neg_root = root / "tests/negative/config"
    expected = json.loads((neg_root / "expected.json").read_text(encoding="utf-8"))
    for f in sorted(neg_root.glob("*.toml")):
        rel = f.name
        if rel not in expected:
            bad.append("negative config %s missing expectation" % rel)
            continue
        try:
            obj = doc.parse_toml(f.read_text(encoding="utf-8"))
        except ValueError as exc:
            bad.append("negative config %s parse error: %s" % (rel, exc))
            continue
        errs = vs.validate(obj, schema)
        if not errs:
            bad.append("negative config %s unexpectedly validated" % rel)
        elif not any(expected[rel] in e for e in errs):
            bad.append("negative config %s expected %r got %r" % (rel, expected[rel], errs[0]))
    # benchmark protocol schema and fixtures
    bench_schema_path = root / "tools/bench/protocol.schema.json"
    if not bench_schema_path.is_file():
        bad.append("tools/bench/protocol.schema.json missing")
    else:
        bs = json.loads(bench_schema_path.read_text(encoding="utf-8"))
        for e in vs.lint_schema(bs, "benchmark.schema.json"):
            bad.append(e)
        for f in sorted((root / "tests/fixtures/bench/valid").glob("*.json")) if (root / "tests/fixtures/bench/valid").is_dir() else [root / "tests/fixtures/bench/valid.json"]:
            rec = json.loads(f.read_text(encoding="utf-8"))
            for e in vs.validate(rec, bs):
                bad.append("bench valid %s: %s" % (f.name, e))
        inv = root / "tests/fixtures/bench/invalid"
        if not inv.is_dir() or not list(inv.glob("*.json")):
            bad.append("benchmark invalid fixtures missing")
        else:
            for f in sorted(inv.glob("*.json")):
                rec = json.loads(f.read_text(encoding="utf-8"))
                if not vs.validate(rec, bs):
                    bad.append("bench invalid %s unexpectedly validated" % f.name)
        # harness placeholder must be schema-valid
        harness = load_mod("bench_harness", root / "tools/bench/harness.py")
        rec = harness.placeholder_record()
        if vs.validate(rec, bs):
            bad.append("harness placeholder invalid: %s" % vs.validate(rec, bs)[0])
    return bad


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-wsfx-") as tmp:
        t = pathlib.Path(tmp)
        vs = load_mod("vs", ROOT / "scripts/ci/validate-schemas.py")
        doc = load_mod("cde", ROOT / "scripts/ci/check-doc-examples.py")
        schema = json.loads((ROOT / "schemas/polyorch.schema.json").read_text(encoding="utf-8"))
        bad_doc = doc.parse_toml('[workspace]\nname="x"\nschema=1\npolyorch="0.1"\n[metadata]\na=1\n')
        if not vs.validate(bad_doc, schema):
            print("validate-workspace-fixtures self-test FAIL: invalid config accepted")
            return 1
        harness = load_mod("bench_harness", ROOT / "tools/bench/harness.py")
        rec = harness.placeholder_record()
        rec.pop("context")
        bs = json.loads((ROOT / "tools/bench/protocol.schema.json").read_text(encoding="utf-8"))
        if not vs.validate(rec, bs):
            print("validate-workspace-fixtures self-test FAIL: invalid benchmark accepted")
            return 1
        print("validate-workspace-fixtures self-test ok: planted invalid config/benchmark red")
        return 0


def main(argv):
    if "--self-test" in argv:
        return self_test()
    bad = scan(ROOT)
    if bad:
        print("validate-workspace-fixtures: %d finding(s)" % len(bad))
        for b in bad[:40]:
            print("  " + b)
        return 1
    print("validate-workspace-fixtures: ok (workspace-min, negative corpus, benchmark protocol)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
