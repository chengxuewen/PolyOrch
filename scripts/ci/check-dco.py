#!/usr/bin/env python3
"""DCO sign-off check for new commits after a recorded cutoff (LR5/T1B-4)."""
import argparse
import json
import pathlib
import re
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
CONFIG_REL = pathlib.Path("docs/governance/dco.json")
SIGNOFF = re.compile(r"^Signed-off-by:\s*(.+?)\s*<([^>]+)>\s*$", re.I)


def git(repo, *args):
    return subprocess.run(["git", "-C", str(repo), *args], capture_output=True, text=True)


def load_config(root):
    p = root / CONFIG_REL
    if not p.is_file():
        raise RuntimeError("%s missing" % CONFIG_REL)
    cfg = json.loads(p.read_text(encoding="utf-8"))
    if cfg.get("schemaVersion") != 1 or not cfg.get("cutoffCommit"):
        raise RuntimeError("dco.json must have schemaVersion=1 and cutoffCommit")
    return cfg


def check_range(root, commit_range, config=None):
    bad = []
    cfg = config or load_config(root)
    cutoff = cfg["cutoffCommit"]
    if git(root, "cat-file", "-e", cutoff + "^{commit}").returncode != 0:
        return ["DCO cutoff commit %s is not available in this clone (fail closed; use full-history checkout)" % cutoff[:12]]
    if not commit_range or not commit_range.strip():
        # CI workflow_dispatch/branch-creation can leave the event range empty; fail closed by
        # checking every commit after the recorded cutoff.
        commit_range = "%s..HEAD" % cutoff
    rev = git(root, "rev-list", "--no-merges", commit_range)
    if rev.returncode != 0:
        return ["cannot enumerate commit range %r: %s" % (commit_range, rev.stderr.strip()[:200])]
    cutoff_full = git(root, "rev-parse", cutoff).stdout.strip()
    for sha in [l.strip() for l in rev.stdout.splitlines() if l.strip()]:
        # Only historical commits at/before the cutoff are exempt; new commits on branches
        # not descended from the cutoff are still checked.
        if git(root, "merge-base", "--is-ancestor", sha, cutoff_full).returncode == 0:
            continue
        body = git(root, "show", "-s", "--format=%B", sha).stdout
        author_email = git(root, "show", "-s", "--format=%ae", sha).stdout.strip().lower()
        committer_email = git(root, "show", "-s", "--format=%ce", sha).stdout.strip().lower()
        sign_emails = []
        for line in body.splitlines():
            m = SIGNOFF.match(line.strip())
            if m:
                sign_emails.append(m.group(2).strip().lower())
        if not sign_emails:
            bad.append("commit %s missing Signed-off-by trailer (use `git commit -s`)" % sha[:12])
        elif not any(e in (author_email, committer_email) for e in sign_emails):
            bad.append("commit %s Signed-off-by email does not match author/committer email" % sha[:12])
    return bad


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-dco-") as tmp:
        t = pathlib.Path(tmp)
        git(t, "init", "-q")
        git(t, "config", "user.name", "Test Author")
        git(t, "config", "user.email", "author@example.invalid")
        (t / "docs/governance").mkdir(parents=True)
        (t / "a.txt").write_text("a\n", encoding="utf-8")
        git(t, "add", ".")
        git(t, "commit", "-q", "-m", "base")
        cutoff = git(t, "rev-parse", "HEAD").stdout.strip()
        cfg = {"schemaVersion": 1, "cutoffCommit": cutoff}
        (t / "docs/governance/dco.json").write_text(json.dumps(cfg), encoding="utf-8")
        git(t, "add", ".")
        git(t, "commit", "-q", "-m", "unsigned change")
        if not check_range(t, "%s..HEAD" % cutoff, cfg):
            print("check-dco self-test FAIL: unsigned new commit accepted")
            return 1
        if not check_range(t, "", cfg):
            print("check-dco self-test FAIL: empty range bypassed DCO check")
            return 1
        (t / "b.txt").write_text("b\n", encoding="utf-8")
        git(t, "add", ".")
        git(t, "commit", "-q", "-s", "-m", "signed change")
        # range includes the previous unsigned commit; only the signed latest is clean
        signed_only = "HEAD~1..HEAD"
        bad = check_range(t, signed_only, cfg)
        if bad:
            print("check-dco self-test FAIL: signed commit rejected: %s" % bad)
            return 1
        (t / "c.txt").write_text("c\n", encoding="utf-8")
        git(t, "add", ".")
        git(t, "commit", "-q", "-m", "wrong signoff\n\nSigned-off-by: Other <other@example.invalid>")
        head_range = "HEAD~1..HEAD"
        if not check_range(t, head_range, cfg):
            print("check-dco self-test FAIL: mismatched signoff email accepted")
            return 1
        # commits at/before cutoff exempt
        if check_range(t, cutoff, cfg):
            print("check-dco self-test FAIL: cutoff historical commit rejected")
            return 1
        print("check-dco self-test ok: unsigned/mismatched red, signed/historical green")
        return 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--range", default="")
    ap.add_argument("--root", default=str(ROOT))
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    try:
        bad = check_range(pathlib.Path(args.root), args.range)
    except (RuntimeError, ValueError, OSError) as exc:
        print("check-dco: %s" % exc, file=sys.stderr)
        return 1
    if bad:
        print("check-dco: %d finding(s)" % len(bad))
        for b in bad:
            print("  " + b)
        return 1
    print("check-dco: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
