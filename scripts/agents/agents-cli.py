#!/usr/bin/env python3
"""Unified agent-config CLI: one entry for every generated host layer.

Subcommands: sync | check [--staged] | status (read-only).
Exit codes: 0 clean, 1 findings (check), 2 guard (a write into the canonical tree).

Single source: <repo>/.agents  (rules, skills, memorys, templates, mcp.json).
Targets: <repo>/.agents/agents/targets.json.

`check --staged` validates the staged index snapshot (git checkout-index into a
temp directory) instead of the worktree, so pre-commit never rewrites the worktree.
"""

import os
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
AGENT_LINKS = os.path.join(ROOT, "scripts", "agents", "mcp-links.py")
SKILLS_LINKS = os.path.join(ROOT, "scripts", "agents", "skills-links.py")
HUBS_LINKS = os.path.join(ROOT, "scripts", "agents", "hubs-links.py")

SUBCOMMANDS = ("sync", "check", "status")


def _run(script, command):
    if not os.path.exists(script):
        print("== %s: FAIL missing required delegate script ==" % os.path.basename(script))
        return 1
    return subprocess.run([sys.executable, script, command], cwd=ROOT).returncode


def _check_staged():
    tmp = tempfile.mkdtemp(prefix="opendiads-index-")
    try:
        prefix = tmp + os.sep
        proc = subprocess.run(
            ["git", "checkout-index", "-a", "--prefix", prefix],
            cwd=ROOT, capture_output=True, text=True)
        if proc.returncode != 0:
            print("== agents-cli: FAIL cannot materialise staged index ==")
            print((proc.stdout + proc.stderr).strip())
            return 1
        cli = os.path.join(tmp, "scripts", "agents", "agents-cli.py")
        if not os.path.exists(cli):
            print("== agents-cli: FAIL staged index lacks scripts/agents/agents-cli.py ==")
            return 1
        return subprocess.run([sys.executable, cli, "check"], cwd=tmp).returncode
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def main(argv):
    if len(argv) < 2 or argv[1] in ("-h", "--help"):
        print(__doc__.strip())
        return 0
    command = argv[1]
    if command not in SUBCOMMANDS:
        print(__doc__.strip())
        return 0
    if command == "check" and "--staged" in argv[2:]:
        return _check_staged()
    rc = 0
    for script in (AGENT_LINKS, SKILLS_LINKS, HUBS_LINKS):
        rc = max(rc, _run(script, command))
    return rc


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
