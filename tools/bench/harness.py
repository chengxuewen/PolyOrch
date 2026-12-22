#!/usr/bin/env python3
"""Benchmark harness scaffold (placeholder + artifact validation) for T0B-4/T1B-3."""
import importlib.util
import json
import pathlib
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
SCHEMA = HERE / "protocol.schema.json"


def load_validator():
    root = HERE.parent.parent
    spec = importlib.util.spec_from_file_location("vs", str(root / "scripts/ci/validate-schemas.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def validate_record(record):
    vs = load_validator()
    schema = json.loads(SCHEMA.read_text(encoding="utf-8"))
    errs = vs.validate(record, schema)
    if isinstance(record, dict) and "measurements" in record:
        if record.get("repeats") != len(record.get("measurements", [])):
            errs.append("repeats (%r) must equal len(measurements) (%d)" % (
                record.get("repeats"), len(record.get("measurements", []))))
        if record.get("placeholderRecord") is True:
            for m in record.get("measurements", []):
                if m.get("graphMs") != 0 or m.get("planMs") != 0 or m.get("peakMemoryBytes") != 0:
                    errs.append("placeholderRecord measurements must be zero")
                    break
    return errs


def placeholder_record():
    return {
        "schemaVersion": 1,
        "placeholderRecord": True,
        "scenario": "targets-100",
        "mode": "cold",
        "repeats": 5,
        "measurements": [
            {"graphMs": 0, "planMs": 0, "peakMemoryBytes": 0} for _ in range(5)
        ],
        "statistics": {"medianMs": 0, "minMs": 0, "maxMs": 0, "medianPeakMemoryBytes": 0},
        "context": {
            "commit": "placeholder",
            "polyorchVersion": "0.1.0",
            "hardware": {"cpuModel": "placeholder", "logicalCpus": 1, "memoryBytes": 0},
            "os": {"name": "linux", "version": "placeholder", "arch": "x86_64", "kernel": "placeholder"},
            "runner": {"kind": "local", "label": "placeholder", "image": "placeholder"},
            "toolchain": {"rust": "1.100.1", "quickjs": "2026-06-04"},
        },
    }


def self_test():
    good = placeholder_record()
    if validate_record(good):
        print("harness self-test FAIL: placeholder record rejected: %s" % validate_record(good))
        return 1
    bad = dict(good)
    bad.pop("context")
    if not validate_record(bad):
        print("harness self-test FAIL: missing-context record accepted")
        return 1
    with tempfile.TemporaryDirectory(prefix="polyorch-bench-") as tmp:
        p = pathlib.Path(tmp) / "r.json"
        p.write_text(json.dumps(good), encoding="utf-8")
        if validate_record(json.loads(p.read_text(encoding="utf-8"))):
            print("harness self-test FAIL: round-trip record rejected")
            return 1
    print("harness self-test ok: placeholder schema-valid, planted missing-field red")
    return 0


def main(argv):
    if "--self-test" in argv:
        return self_test()
    if "--placeholder" in argv:
        rec = placeholder_record()
        errs = validate_record(rec)
        if errs:
            print("harness: placeholder invalid: %s" % errs, file=sys.stderr)
            return 1
        print(json.dumps(rec, sort_keys=True))
        return 0
    if "--validate" in argv:
        i = argv.index("--validate")
        if i + 1 >= len(argv):
            print("usage: harness.py --validate <artifact.json>", file=sys.stderr)
            return 2
        try:
            data = json.loads(pathlib.Path(argv[i + 1]).read_text(encoding="utf-8"))
        except (OSError, ValueError) as exc:
            print("harness: cannot read artifact: %s" % exc, file=sys.stderr)
            return 1
        errs = validate_record(data)
        if errs:
            print("\n".join(errs), file=sys.stderr)
            return 1
        print("harness: valid benchmark artifact")
        return 0
    print("usage: harness.py [--self-test | --placeholder | --validate FILE]", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
