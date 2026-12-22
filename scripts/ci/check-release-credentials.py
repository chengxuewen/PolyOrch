#!/usr/bin/env python3
"""Release credential record check (solo-maintainer waiver, D71)."""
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
    docs_path = root / "docs/governance/release-credentials-drill.md"
    docs_text = docs_path.read_text(encoding="utf-8", errors="ignore") if docs_path.is_file() else ""
    if SECRET_RE.search(text) or SECRET_RE.search(docs_text):
        bad.append("release credential record appears to contain a secret value")
    try:
        rec = json.loads(text)
    except ValueError as exc:
        return bad + ["%s invalid JSON: %s" % (RECORD_REL, exc)]
    for key in ("schemaVersion", "owner", "primary", "backupAccessMethod", "policy", "secondCustodianRequired", "noSecretValuesInRepo"):
        if key not in rec:
            bad.append("credential record missing %s" % key)
    if rec.get("schemaVersion") != 1:
        bad.append("credential record schemaVersion must be 1")
    if rec.get("noSecretValuesInRepo") is not True:
        bad.append("credential record must assert noSecretValuesInRepo=true")
    if rec.get("secondCustodianRequired") is not False:
        if release_gate:
            drill = rec.get("recoveryDrill") or {}
            if rec.get("secondCustodianRequired") is not True:
                bad.append("secondCustodianRequired must be boolean")
            if drill.get("status") != "verified" or not rec.get("secondCustodian"):
                bad.append("release blocked: legacy second-custodian requirement enabled but not verified")
    return bad


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-cred-") as tmp:
        t = pathlib.Path(tmp)
        (t / "docs/governance").mkdir(parents=True)
        (t / "docs/governance/release-credentials-drill.md").write_text("solo-maintainer waiver\n", encoding="utf-8")
        rec = {
            "schemaVersion": 1, "owner": "maintainer", "primary": "protected env",
            "backupAccessMethod": "owner-managed backup outside repo",
            "policy": "solo-maintainer waiver",
            "secondCustodianRequired": False, "noSecretValuesInRepo": True,
        }
        p = t / RECORD_REL
        p.write_text(json.dumps(rec), encoding="utf-8")
        if scan(t, release_gate=True):
            print("check-release-credentials self-test FAIL: solo waiver rejected: %s" % scan(t, release_gate=True))
            return 1
        secret = dict(rec, primary="ghp_" + "a" * 30)
        p.write_text(json.dumps(secret), encoding="utf-8")
        if not scan(t):
            print("check-release-credentials self-test FAIL: secret-like value accepted")
            return 1
        legacy = dict(rec, secondCustodianRequired=True)
        p.write_text(json.dumps(legacy), encoding="utf-8")
        if not scan(t, release_gate=True):
            print("check-release-credentials self-test FAIL: unverified legacy requirement accepted")
            return 1
        p.write_text(json.dumps(rec), encoding="utf-8")
        (t / RECORD_REL).unlink()
        if not scan(t):
            print("check-release-credentials self-test FAIL: missing record accepted")
            return 1
        print("check-release-credentials self-test ok: secret/unverified/missing red, solo-waiver green")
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
