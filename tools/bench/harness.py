#!/usr/bin/env python3
"""Benchmark harness scaffold (placeholder mode until the protocol is frozen).

Placeholder output carries only scaffold markers; real 100/1k/10k runs and the
machine-readable baseline artifact arrive with T0A-5/T0B-4/T1B-3.
"""
import json
import sys
import tempfile
import pathlib

REQUIRED = ("schemaVersion", "mode", "protocol", "targets")


def validate_record(record):
    bad = []
    if not isinstance(record, dict):
        return ["record must be an object"]
    for key in REQUIRED:
        if key not in record:
            bad.append("missing %s" % key)
    if record.get("mode") not in ("placeholder", "eventual"):
        bad.append("invalid mode")
    if record.get("mode") == "placeholder" and record.get("schemaVersion") != 0:
        bad.append("placeholder schemaVersion must be 0")
    return bad


def placeholder_record():
    return {
        "schemaVersion": 0,
        "mode": "placeholder",
        "protocol": "pending-T0B-4",
        "targets": [],
        "note": "benchmark protocol/baseline finalized in T0A-5/T0B-4/T1B-3",
    }


def self_test():
    good = placeholder_record()
    if validate_record(good):
        print("harness self-test FAIL: placeholder record rejected")
        return 1
    bad = dict(good)
    bad.pop("targets")
    if not validate_record(bad):
        print("harness self-test FAIL: missing-field record accepted")
        return 1
    with tempfile.TemporaryDirectory(prefix="polyorch-bench-") as tmp:
        p = pathlib.Path(tmp) / "r.json"
        p.write_text(json.dumps(good), encoding="utf-8")
        if validate_record(json.loads(p.read_text(encoding="utf-8"))):
            print("harness self-test FAIL: round-trip record rejected")
            return 1
    print("harness self-test ok: placeholder green, planted missing-field red")
    return 0


def main(argv):
    if "--self-test" in argv:
        return self_test()
    if "--placeholder" in argv:
        rec = placeholder_record()
        assert not validate_record(rec)
        print(json.dumps(rec, sort_keys=True))
        return 0
    print("usage: harness.py [--self-test | --placeholder]", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
