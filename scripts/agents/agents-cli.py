#!/usr/bin/env python3
"""Unified agent-config CLI: one entry for every generated host layer.

Subcommands: sync | check [--staged] | status (read-only).
Exit codes: 0 clean, 1 findings (check), 2 guard (a write into the canonical tree).

Single source: <repo>/.agents (rules, skills, memorys, templates, targets.json, mcp.json).
AgentsKit owns `.mcp.json`, `.opencode/opencode.json` mcp{}, and `.opencode/agents/*`;
PolyOrch owns AGENTS.md marked regions, SKILL.md, and CONSTRAINTS.md.

`check --staged` materializes the staged index into a temp directory and runs the checks
there; AgentsKit comes from the real checkout so pre-commit never rewrites the worktree.
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SKILLS_LINKS = os.path.join(ROOT, "scripts", "agents", "skills-links.py")
HUBS_LINKS = os.path.join(ROOT, "scripts", "agents", "hubs-links.py")
AGENT_LINT = os.path.join(ROOT, "scripts", "agents", "agent-lint.py")
AGENTSKIT_DEV_ENV = "POLYORCH_AGENTSKIT_DEV"

SUBCOMMANDS = ("sync", "check", "status")


def _agentskit_dev():
    override = os.environ.get(AGENTSKIT_DEV_ENV)
    if override:
        return override
    return os.path.join(ROOT, "tools", "AgentsKit", "scripts", "dev.py")


def _run(script, command=None):
    if not os.path.exists(script):
        print("== %s: FAIL missing required delegate script ==" % os.path.basename(script))
        return 1
    args = [sys.executable, script]
    if command:
        args.append(command)
    return subprocess.run(args, cwd=ROOT).returncode


def _run_agentskit(args):
    dev = _agentskit_dev()
    if not os.path.exists(dev):
        print("== agents-cli: FAIL missing required AgentsKit dev helper (%s) ==" % dev)
        return 1
    return subprocess.run([sys.executable, dev, "--repo", ROOT] + list(args), cwd=ROOT).returncode


def _agentskit_check():
    dev = _agentskit_dev()
    if not os.path.exists(dev):
        print("== agents-cli: FAIL missing required AgentsKit dev helper (%s) ==" % dev)
        return 1
    proc = subprocess.run(
        [sys.executable, dev, "--repo", ROOT, "check", "--json"],
        cwd=ROOT, capture_output=True, text=True)
    if proc.returncode not in (0, 1) or not proc.stdout.strip():
        print("== agents-cli: FAIL AgentsKit check failed to run (exit %d) ==" % proc.returncode)
        if proc.stderr.strip():
            print(proc.stderr.strip())
        return 1
    try:
        data = json.loads(proc.stdout)
    except ValueError as exc:
        print("== agents-cli: FAIL invalid AgentsKit check JSON: %s ==" % exc)
        return 1
    findings = data.get("findings") or []
    errors = [f for f in findings if f.get("severity") == "error"]
    for finding in findings:
        print("== agents-kit: [%s] %s %s: %s" % (
            finding.get("severity"), finding.get("code"),
            finding.get("path"), finding.get("message")))
    if errors or not data.get("ok", False):
        print("== agents-cli: AgentsKit check failed (%d error(s), %d warning(s)) =="
              % (len(errors), len(findings) - len(errors)))
        return 1
    print("== agents-cli: AgentsKit check ok (%d warning(s)) ==" % len(findings))
    return 0


def _sync():
    # --force keeps the canonical full rewrite of generated host MCP configs.
    rc = _run_agentskit(["sync", "--force"])
    return max(rc, _run(HUBS_LINKS, "sync"))


def _check():
    rc = _agentskit_check()
    rc = max(rc, _run(SKILLS_LINKS, "check"))
    rc = max(rc, _run(HUBS_LINKS, "check"))
    rc = max(rc, _run(AGENT_LINT))
    return rc


def _status():
    rc = _run_agentskit(["status"])
    rc = max(rc, _run(SKILLS_LINKS, "status"))
    rc = max(rc, _run(HUBS_LINKS, "status"))
    return rc


def _check_staged():
    tmp = tempfile.mkdtemp(prefix="polyorch-index-")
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
        env = dict(os.environ)
        env[AGENTSKIT_DEV_ENV] = _agentskit_dev()
        return subprocess.run([sys.executable, cli, "check"], cwd=tmp, env=env).returncode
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
    if command == "sync":
        return _sync()
    if command == "check":
        return _check()
    return _status()


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
