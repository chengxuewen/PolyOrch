#!/usr/bin/env python3
"""D66/LR3 AgentsKit boundary: license/archiving/pack-copy gate + fetchable pin record."""
import argparse
import hashlib
import json
import pathlib
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
STATUS_REL = pathlib.Path("docs/governance/agentskit-status.json")


def git(repo, *args):
    return subprocess.run(["git", "-C", str(repo), *args], capture_output=True, text=True)


def tracked_files(repo):
    r = git(repo, "ls-files", "-z")
    if r.returncode != 0:
        return []
    return [p for p in r.stdout.split("\0") if p]


def scan(root, release_gate=False):
    bad = []
    sp = root / STATUS_REL
    if not sp.is_file():
        return ["%s missing" % STATUS_REL]
    try:
        status = json.loads(sp.read_text(encoding="utf-8"))
    except ValueError as exc:
        return ["agentskit-status.json invalid: %s" % exc]
    required = ("pin", "license", "license_status", "public_distribution_allowed",
                "archiving_allowed", "pack_copy_allowed", "carry_policy", "open_items", "owner")
    for key in required:
        if key not in status:
            bad.append("agentskit-status.json missing %s" % key)
    if bad:
        return bad
    license_ok = status.get("license_status") == "confirmed"
    internal_ok = status.get("license_status") in ("confirmed", "internal-use-confirmed")
    if not license_ok:
        if status.get("public_distribution_allowed") is not False:
            bad.append("unresolved license must block public distribution")
        if status.get("archiving_allowed") is not False:
            bad.append("unresolved license must block archiving/exposure")
        if status.get("pack_copy_allowed") is not False:
            bad.append("unresolved license must block pack/template copies")
        if release_gate:
            bad.append("release blocked: AgentsKit public-distribution license not confirmed (docs/governance/agentskit-status.json)")
    if not internal_ok and status.get("internal_use_allowed") is True:
        bad.append("internal_use_allowed=true requires internal-use-confirmed or confirmed license status")
    if status.get("pack_copy_allowed") is True and not license_ok:
        bad.append("pack/template copies need a confirmed public license and a new ruling")
    if not status.get("owner"):
        bad.append("agentskit-status.json missing owner")
    if not status.get("open_items"):
        bad.append("agentskit-status.json missing open_items")
    # no pack/template copies from the submodule into tracked PolyOrch files
    sub = root / "tools/AgentsKit"
    if not sub.is_dir() or not (sub / ".git").exists():
        bad.append("tools/AgentsKit submodule missing or uninitialized (fails closed)")
    else:
        actual_head = git(sub, "rev-parse", "HEAD").stdout.strip()
        if actual_head != status.get("pin", ""):
            bad.append("submodule HEAD %s != recorded pin %s" % (actual_head[:12], status.get("pin", "")[:12]))
        pack_hashes = {}
        for base in (sub / "packs", sub / "templates"):
            if base.is_dir():
                for p in base.rglob("*"):
                    if p.is_file():
                        pack_hashes.setdefault(hashlib.sha256(p.read_bytes()).hexdigest(), str(p.relative_to(sub)))
        overlap=set((status.get("allowed_pre_existing_overlap") or {}).get("paths", []))
        generated = {
            item.get("path")
            for item in (status.get("allowed_generated_template_outputs") or [])
            if isinstance(item, dict) and item.get("path") and item.get("generator") and item.get("template")
        }
        for rel in tracked_files(root):
            if rel.startswith("tools/AgentsKit/"):
                continue
            if rel in overlap:
                continue
            p = root / rel
            if p.is_file():
                h = hashlib.sha256(p.read_bytes()).hexdigest()
                if h in pack_hashes:
                    if rel in generated:
                        continue
                    bad.append("pack/template copy detected in %s (from %s)" % (rel, pack_hashes[h]))
    # fetchable pin: pin commit must be reachable from configured remote-tracking main,
    # unless an explicit user-approved carry policy is recorded.
    pin = status.get("pin", "")
    sub = root / "tools/AgentsKit"
    fetchable = False
    if sub.is_dir() and pin:
        if git(sub, "merge-base", "--is-ancestor", pin, "refs/remotes/origin/main").returncode == 0:
            fetchable = True
        elif git(sub, "rev-parse", "--verify", "refs/remotes/origin/main").returncode != 0:
            # configured remote branch unknown: state as not verified
            fetchable = False
    carry = status.get("carry_policy") or {}
    approved_carry = bool(carry.get("approved_by_user") is True and carry.get("record"))
    if not fetchable and not approved_carry:
        bad.append("submodule pin %s is not fetchable from configured remote and no "
                   "user-approved carry policy record exists" % pin[:12])
    if fetchable and not status.get("pin_in_remote", False):
        bad.append("agentskit-status.json pin_in_remote must be true when pin is fetchable")
    return bad


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-ak-") as tmp:
        t = pathlib.Path(tmp)
        (t / "docs/governance").mkdir(parents=True)
        (t / "tools/AgentsKit/packs/x").mkdir(parents=True)
        (t / "tools/AgentsKit/templates").mkdir(parents=True)
        (t / "tools/AgentsKit/packs/x/p.md").write_text("pack content\n", encoding="utf-8")
        (t / "scripts").mkdir()
        (t / "scripts/a.sh").write_text("independent\n", encoding="utf-8")
        # build a tiny git submodule-like repo with pin not on origin/main
        sub = t / "tools/AgentsKit"
        git(sub, "init", "-q")
        git(sub, "config", "user.email", "t@example.invalid")
        git(sub, "config", "user.name", "t")
        git(sub, "add", ".")
        git(sub, "commit", "-q", "-m", "base")
        base = git(sub, "rev-parse", "HEAD").stdout.strip()
        git(sub, "update-ref", "refs/remotes/origin/main", base)
        (t / "unrelated").write_text("x", encoding="utf-8")
        git(t, "init", "-q")
        git(t, "config", "user.email", "t@example.invalid")
        git(t, "config", "user.name", "t")
        git(t, "add", ".")
        git(t, "commit", "-q", "-m", "base")
        status = {
            "pin": base, "license": "UNLICENSED", "license_status": "pending-owner",
            "public_distribution_allowed": False, "archiving_allowed": False,
            "pack_copy_allowed": False, "carry_policy": {"approved_by_user": False},
            "open_items": ["license"], "owner": "maintainer", "pin_in_remote": True,
        }
        (t / STATUS_REL).write_text(json.dumps(status), encoding="utf-8")
        if scan(t):
            print("check-agentskit-boundary self-test FAIL: clean fixture rejected: %s" % scan(t))
            return 1
        if not scan(t, release_gate=True):
            print("check-agentskit-boundary self-test FAIL: unresolved release gate accepted")
            return 1
        # unpushed pin red
        git(sub, "config", "user.email", "t@example.invalid")
        (sub / "new.txt").write_text("new\n", encoding="utf-8")
        git(sub, "add", "new.txt")
        git(sub, "commit", "-q", "-m", "unpushed")
        pin2 = git(sub, "rev-parse", "HEAD").stdout.strip()
        status["pin"] = pin2
        status["pin_in_remote"] = False
        (t / STATUS_REL).write_text(json.dumps(status), encoding="utf-8")
        if not scan(t):
            print("check-agentskit-boundary self-test FAIL: unpushed pin not caught")
            return 1
        status["carry_policy"] = {"approved_by_user": True, "record": "user approved carry"}
        (t / STATUS_REL).write_text(json.dumps(status), encoding="utf-8")
        if scan(t):
            print("check-agentskit-boundary self-test FAIL: approved carry policy rejected: %s" % scan(t))
            return 1
        # pack copy red
        (t / "scripts/copied.sh").write_text("pack content\n", encoding="utf-8")
        git(t, "add", "scripts/copied.sh")
        if not scan(t):
            print("check-agentskit-boundary self-test FAIL: pack copy not caught")
            return 1
        git(t, "rm", "-q", "--cached", "scripts/copied.sh")
        (t / "scripts/copied.sh").unlink()
        # pin mismatch vs actual submodule HEAD red
        status["carry_policy"] = {"approved_by_user": True, "record": "user approved carry"}
        status["pin_in_remote"] = False
        status["pin"] = "0" * 40
        (t / STATUS_REL).write_text(json.dumps(status), encoding="utf-8")
        if not scan(t):
            print("check-agentskit-boundary self-test FAIL: submodule HEAD mismatch not caught")
            return 1
        status["pin"] = pin2
        # archive/public/pack allowed while unresolved red
        for field in ("public_distribution_allowed", "archiving_allowed", "pack_copy_allowed"):
            status[field] = True
            (t / STATUS_REL).write_text(json.dumps(status), encoding="utf-8")
            if not scan(t):
                print("check-agentskit-boundary self-test FAIL: %s allowed while unresolved" % field)
                return 1
            status[field] = False
        print("check-agentskit-boundary self-test ok: license/pin/copy/archive-pack/release cases red/green")
        return 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--release-gate", action="store_true")
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    bad = scan(ROOT, release_gate=args.release_gate)
    if bad:
        print("check-agentskit-boundary: %d finding(s)" % len(bad))
        for b in bad:
            print("  " + b)
        return 1
    print("check-agentskit-boundary: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
