#!/usr/bin/env python3
"""Unified agent-config CLI: one entry for every generated host layer.

Subcommands: sync [--fetch] | check [--staged] | status (read-only).
Exit codes: 0 clean, 1 findings/guard failure (check), 2 usage/guard (a write into
the canonical tree or bad flags).

Guard: the in-repo submodule marker and its commit pin (from
docs/governance/agentskit-status.json) are verified on every call; read commands
fail closed offline with a bootstrap hint. Write commands auto-initialize a
missing submodule; `--fetch` (write commands only) forces the pinned update.
POLYORCH_AGENTSKIT_DEV is a test-only override that skips the pin check;
AGENTS_KIT_FORBID_DEV=1 refuses that override. POLYORCH_AGENTSKIT_ROOT (or the
staged transport variable) points the guard at a strict pin-checked repo root.

Single source: <repo>/.agents (rules, skills, memorys, templates, targets.json, mcp.json).
AgentsKit owns `.mcp.json`, `.opencode/opencode.json` mcp{}, `.opencode/agents/*`, and the
`agents-memory`/`agents-mcp` AGENTS.md markers; PolyOrch owns `polyorch-skills`/`polyorch-memory`
marked regions, SKILL.md, and CONSTRAINTS.md.

`check --staged` materializes the staged index into a temp directory and runs the checks
there; AgentsKit comes from the real checkout so pre-commit never rewrites the worktree.
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
SKILLS_LINKS = os.path.join(ROOT, "scripts", "agents", "skills-links.py")
HUBS_LINKS = os.path.join(ROOT, "scripts", "agents", "hubs-links.py")
AGENT_LINT = os.path.join(ROOT, "scripts", "agents", "agent-lint.py")
AGENTSKIT_DEV_ENV = "POLYORCH_AGENTSKIT_DEV"
AGENTSKIT_ROOT_ENV = "POLYORCH_AGENTSKIT_ROOT"
AGENTSKIT_STAGED_ROOT_ENV = "POLYORCH_AGENTSKIT_STAGED_ROOT"
AGENTSKIT_FORBID_DEV_ENV = "AGENTS_KIT_FORBID_DEV"
BOOTSTRAP_HINT = "run ./polyorch.sh agents sync or git submodule update --init --recursive"

SUBCOMMANDS = ("sync", "check", "status")


def _guard_root():
    return (os.environ.get(AGENTSKIT_ROOT_ENV)
            or os.environ.get(AGENTSKIT_STAGED_ROOT_ENV) or ROOT)


def _agentskit_dev():
    override = os.environ.get(AGENTSKIT_DEV_ENV)
    if override:
        return override
    return os.path.join(_guard_root(), "tools", "AgentsKit", "scripts", "dev.py")


def _pin_check():
    """Return (ok, message). Strict pin check unless test-only dev override."""
    override = os.environ.get(AGENTSKIT_DEV_ENV)
    if override:
        if os.environ.get(AGENTSKIT_FORBID_DEV_ENV) == "1":
            return False, ("AgentsKit dev override refused (%s=1): unset %s"
                           % (AGENTSKIT_FORBID_DEV_ENV, AGENTSKIT_DEV_ENV))
        return True, ""
    dev = _agentskit_dev()
    if not os.path.exists(dev):
        return False, ("missing required AgentsKit dev helper (%s); %s"
                       % (dev, BOOTSTRAP_HINT))
    status = os.path.join(_guard_root(), "docs", "governance", "agentskit-status.json")
    try:
        with open(status, encoding="utf-8") as fh:
            pin = (json.load(fh) or {}).get("pin")
    except (OSError, ValueError) as exc:
        return False, "missing/invalid AgentsKit pin record (%s): %s" % (status, exc)
    if not isinstance(pin, str) or not pin:
        return False, "missing/invalid AgentsKit pin record (%s): empty pin" % status
    kit = os.path.join(_guard_root(), "tools", "AgentsKit")
    proc = subprocess.run(["git", "-C", kit, "rev-parse", "HEAD"],
                          capture_output=True, text=True)
    head = proc.stdout.strip()
    if proc.returncode != 0 or not head:
        return False, ("cannot verify AgentsKit pin (git rev-parse HEAD failed in %s); %s"
                       % (kit, BOOTSTRAP_HINT))
    if head != pin:
        return False, ("AgentsKit pin mismatch: HEAD %s != pin %s; "
                       "run ./polyorch.sh agents sync --fetch" % (head, pin))
    return True, ""


def _submodule_init(fetch):
    args = ["git", "-C", _guard_root(), "submodule", "update",
            "--init", "--recursive"]
    if fetch:
        args.append("--force")
    proc = subprocess.run(args, capture_output=True, text=True)
    if proc.returncode != 0:
        print("== agents-cli: FAIL submodule initialization failed ==")
        detail = (proc.stdout + proc.stderr).strip()
        if detail:
            print(detail)
        return False
    return True


def _guard(command, args):
    """Return None to proceed, else an exit code. Mutates args to strip --fetch."""
    is_write = command == "sync"
    fetch = "--fetch" in args
    while "--fetch" in args:
        args.remove("--fetch")
    if fetch and not is_write:
        print("== agents-cli: FAIL --fetch is accepted only on write commands "
              "(use: agents sync --fetch) ==")
        return 2
    ok, message = _pin_check()
    if ok:
        return None
    missing_marker = message.startswith("missing required AgentsKit dev helper")
    if is_write and (missing_marker or fetch):
        if not _submodule_init(fetch):
            return 1
        ok, message = _pin_check()
        if ok:
            return None
    print("== agents-cli: FAIL " + message)
    return 1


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


def memory_freshness(canonical_dir, mirror_dir, index_file):
    """Read-only freshness comparison; no engine/sqlite/DB access or writes."""
    def hashes(base):
        out = {}
        if not os.path.isdir(base):
            return out
        for dirpath, _dirs, files in os.walk(base):
            for filename in sorted(files):
                if not filename.endswith(".md"):
                    continue
                full = os.path.join(dirpath, filename)
                rel = os.path.relpath(full, base).replace(os.sep, "/")
                try:
                    with open(full, "rb") as handle:
                        data = handle.read()
                except OSError:
                    continue
                import hashlib

                out[rel] = (hashlib.sha256(data).hexdigest(), len(data))
        return out

    canon = hashes(canonical_dir)
    mirror = hashes(mirror_dir)
    missing = sorted(set(canon) - set(mirror))
    extra = sorted(set(mirror) - set(canon))
    changed = sorted(
        rel for rel in set(canon) & set(mirror) if canon[rel][0] != mirror[rel][0]
    )
    state = "fresh"
    if not canon:
        state = "missing"
    elif missing or extra or changed:
        state = "stale"
    index_stat = None
    try:
        index_stat = os.stat(index_file)
    except OSError:
        index_stat = None
    if state == "fresh":
        if index_stat is None:
            state = "index-behind"
        else:
            newest_mirror = 0.0
            for dirpath, _dirs, files in os.walk(mirror_dir):
                for filename in files:
                    if filename.endswith(".md"):
                        try:
                            newest_mirror = max(newest_mirror, os.stat(os.path.join(dirpath, filename)).st_mtime)
                        except OSError:
                            pass
            if newest_mirror > index_stat.st_mtime:
                state = "index-behind"
    canonical_bytes = sum(size for _digest, size in canon.values())
    decisions_bytes = sum(size for rel, (_d, size) in canon.items() if rel.startswith("decisions/"))
    warnings = []
    if decisions_bytes > 100000:
        warnings.append("decisions/ exceeds 100000 bytes; consider archiving per C8")
    return {
        "state": state,
        "canonical": sorted(canon),
        "missing": missing,
        "extra": extra,
        "changed": changed,
        "canonical_files": len(canon),
        "mirror_files": len(mirror),
        "canonical_bytes": canonical_bytes,
        "decisions_bytes": decisions_bytes,
        "index_present": index_stat is not None,
        "warnings": warnings,
    }


def _memory_status_block():
    try:
        if HERE not in sys.path:
            sys.path.insert(0, HERE)
        import memory_descriptor

        desc = memory_descriptor.resolve(ROOT)
        if desc.get("fail_closed"):
            return ["memory freshness: disabled/fail-closed (%s)" % "; ".join(desc["problems"])]
        if desc.get("backend") != "basic-memory" or not desc.get("mcp_enabled"):
            return ["memory freshness: disabled (backend=%s)" % desc.get("backend")]
        workspace = (desc.get("policy") or {}).get("path_defaults", {}).get(
            "workspace", ".cache/agents-kit/memory/basic-memory"
        )
        ws = os.path.join(ROOT, *workspace.split("/"))
        info = memory_freshness(
            os.path.join(ROOT, ".agents", "memorys"),
            os.path.join(ws, "notes"),
            os.path.join(ws, "state", "memory.db"),
        )
    except Exception as exc:  # advisory only
        return ["memory freshness: unavailable (%s)" % exc]
    lines = [
        "memory freshness: %s (canonical=%d files/%d B, mirror=%d files, index=%s)"
        % (
            info["state"],
            info["canonical_files"],
            info["canonical_bytes"],
            info["mirror_files"],
            "present" if info["index_present"] else "missing",
        )
    ]
    if info["missing"]:
        lines.append("  missing in mirror: %s" % ", ".join(info["missing"]))
    if info["extra"]:
        lines.append("  extra in mirror: %s" % ", ".join(info["extra"]))
    if info["changed"]:
        lines.append("  changed in mirror: %s" % ", ".join(info["changed"]))
    for warning in info["warnings"]:
        lines.append("  advisory: %s" % warning)
    lines.append(
        "  refresh: python3 scripts/agents/agents-cli.py sync && "
        "pixi run --manifest-path .agents/pixi.toml -e default memory-index"
    )
    return lines


def _sync():
    # --force keeps the canonical full rewrite of generated host MCP configs.
    rc = _run_agentskit(["sync", "--force"])
    rc = max(rc, _run(HUBS_LINKS, "sync"))
    try:
        if HERE not in sys.path:
            sys.path.insert(0, HERE)
        import memory_descriptor

        desc = memory_descriptor.resolve(ROOT)
        if desc.get("backend") == "basic-memory" and desc.get("mcp_enabled") and not desc.get("fail_closed"):
            print("[memory] mirror refreshed; next: pixi run --manifest-path .agents/pixi.toml -e default memory-index")
    except Exception:
        pass
    return rc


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
    for line in _memory_status_block():
        print("== " + line)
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
        env[AGENTSKIT_STAGED_ROOT_ENV] = ROOT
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
    rest = list(argv[2:])
    guard = _guard(command, rest)
    if guard is not None:
        return guard
    if command == "check" and "--staged" in rest:
        return _check_staged()
    if command == "sync":
        return _sync()
    if command == "check":
        return _check()
    return _status()


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
