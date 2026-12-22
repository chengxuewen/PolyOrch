#!/usr/bin/env python3
"""Release credential backup/second-custodian drill record check (T1B-1/T1B-4)."""
import argparse
import json
import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
RECORD_REL = pathlib.Path("docs/governance/release-credentials.json")
SECRET_RE = re.compile(r"(sk-[A-Za-z0-9]{20,}|ghp_[A-Za-z0-9]{20,}|-----BEGIN [A-Z ]*PRIVATE KEY-----|password\s*[:=]\s*\S+)")


def scan(root, release_gate=False):
    bad = []
    path = root / RECORD_REL
    if not path.is_file():
        return ["%s missing" % RECORD_REL]
    text = path.read_text(encoding="utf-8", errors="ignore")
    if SECRET_RE.search(text) or SECRET_RE.search((root / "docs/governance/release-credentials-drill.md").read_text(encoding="utf-8", errors="ignore")):
        bad.append("credential drill record appears to contain a secret value")
    try:
        rec = json.loads(text)
    except ValueError as exc:
        return bad + ["%s invalid JSON: %s" % (RECORD_REL, exc)]
    for key in ("schemaVersion", "owner", "primary", "backupAccessMethod", "secondCustodian", "recoveryDrill", "noSecretValuesInRepo"):
        if key not in rec:
            bad.append("credential record missing %s" % key)
    if rec.get("schemaVersion") != 1:
        bad.append("credential record schemaVersion must be 1")
    if rec.get("noSecretValuesInRepo") is not True:
        bad.append("credential record must assert noSecretValuesInRepo=true")
    drill = rec.get("recoveryDrill") or {}
    status = drill.get("status")
    if status not in ("pending", "verified"):
        bad.append("recoveryDrill.status must be pending or verified")
    if release_gate:
        if status != "verified":
            bad.append("release blocked: credential backup/second-custodian recovery drill not verified (docs/governance/release-credentials.json)")
        if not drill.get("date") or str(drill.get("date")).startswith("TBD"):
            bad.append("release blocked: recovery drill date missing")
        if not rec.get("secondCustodian") or str(rec.get("secondCustodian")).startswith("TBD"):
            bad.append("release blocked: second custodian not assigned")
        if str(rec.get("backupAccessMethod", "")).startswith("TBD"):
            bad.append("release blocked: backup access method not recorded")
    return bad


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-cred-") as tmp:
        t = pathlib.Path(tmp)
        (t / "docs/governance").mkdir(parents=True)
        (t / "docs/governance/release-credentials-drill.md").write_text("drill\n", encoding="utf-8")
        rec = {
            "schemaVersion": 1, "owner": "maintainer", "primary": "protected env",
            "backupAccessMethod": "encrypted offline backup held by custodian",
            "secondCustodian": "custodian-b",
            "recoveryDrill": {"status": "verified", "date": "2026-12-22", "record": "drill-1"},
            "noSecretValuesInRepo": True,
        }
        p = t / RECORD_REL
        p.write_text(json.dumps(rec), encoding="utf-8")
        if scan(t, release_gate=True):
            print("check-release-credentials self-test FAIL: valid record rejected: %s" % scan(t, release_gate=True))
            return 1
        pending = json.loads(json.dumps(rec)); pending["recoveryDrill"]["status"] = "pending"
        p.write_text(json.dumps(pending), encoding="utf-8")
        if scan(t):
            print("check-release-credentials self-test FAIL: pending record rejected outside release gate")
            return 1
        if not scan(t, release_gate=True):
            print("check-release-credentials self-test FAIL: pending drill accepted at release gate")
            return 1
        secret = json.loads(json.dumps(rec)); secret["primary"] = "ghp_" + "a" * 30
        p.write_text(json.dumps(secret), encoding="utf-8")
        if not scan(t):
            print("check-release-credentials self-test FAIL: secret-like value accepted")
            return 1
        print("check-release-credentials self-test ok: pending/secret red, verified green")
        return 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--release-gate", action="store_true")
    ap.add_argument("--root", default=str(ROOT))
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    bad = scan(pathlib.Path(args.root), release_gate=args.release_gate)
    if bad:
        print("check-release-credentials: %d finding(s)" % len(bad))
        for b in bad:
            print("  " + b)
        return 1
    print("check-release-credentials: ok" + (" (release gate)" if args.release_gate else ""))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
