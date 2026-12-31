#!/usr/bin/env python3
"""Unified agent-config CLI: one entry for every generated host layer.

Subcommands: sync [--fetch] | check [--staged] | status (read-only) |
mcp <action> [options] (thin forwarder to the pinned AgentsKit helper).

MCP actions: list | status | pins | setup [--force] | sync [--force] | index |
usage | enable <name> | disable <name> (default status; unknown exits 2).
Read MCP actions (list/status/pins/usage) are offline/read-only and fail closed on
a missing/mismatched AgentsKit pin; write actions (setup/sync/index/enable/disable)
accept the host guard flag --fetch (stripped before forwarding) and auto-initialize
a missing submodule. `mcp usage` keeps its frozen thin-forwarder contract: a
missing/invalid AgentsKit helper prints a fixed error and exits 1 even with JSON or
help output; upstream exit codes/help are propagated unchanged.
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
import stat
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
AGENTSKIT_DEV_ENV = "POLYORCH_AGENTSKIT_DEV"
AGENTSKIT_ROOT_ENV = "POLYORCH_AGENTSKIT_ROOT"
AGENTSKIT_STAGED_ROOT_ENV = "POLYORCH_AGENTSKIT_STAGED_ROOT"
AGENTSKIT_FORBID_DEV_ENV = "AGENTS_KIT_FORBID_DEV"
BOOTSTRAP_HINT = "run ./polyorch.sh agents sync or git submodule update --init --recursive"

SUBCOMMANDS = ("sync", "check", "status", "mcp")
MCP_READ_COMMANDS = ("list", "status", "pins", "usage")
MCP_WRITE_COMMANDS = ("setup", "sync", "index", "enable", "disable")
MCP_SUBCOMMANDS = MCP_READ_COMMANDS + MCP_WRITE_COMMANDS
MCP_USAGE = "usage: agents-cli.py mcp list|status|pins|setup [--force]|sync [--force]|index|usage|enable <name>|disable <name>"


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


def _upstream_kit():
    kit = os.path.dirname(os.path.dirname(_agentskit_dev()))
    if kit not in sys.path:
        sys.path.insert(0, kit)
    return kit


def _upstream_memory():
    _upstream_kit()
    from agents_kit import memory as upstream_memory

    return upstream_memory


def _resolve_memory_descriptor():
    _upstream_kit()
    from agents_kit import memory_policy

    return memory_policy.resolve_memory_descriptor(
        ROOT, policy_path=os.path.join(HERE, "memory-env-policy.json")
    )


def _memory_status_block():
    try:
        desc = _resolve_memory_descriptor()
        if desc.get("fail_closed"):
            return ["memory freshness: disabled/fail-closed (%s)" % "; ".join(desc["problems"])]
        if desc.get("backend") != "basic-memory" or not desc.get("mcp_enabled"):
            return ["memory freshness: disabled (backend=%s)" % desc.get("backend")]
        workspace = (desc.get("policy") or {}).get("path_defaults", {}).get(
            "workspace", ".cache/agents-kit/memory/basic-memory"
        )
        ws = os.path.join(ROOT, *workspace.split("/"))
        info = _upstream_memory().memory_freshness(
            os.path.join(ROOT, ".agents", "memorys"),
            os.path.join(ws, "notes"),
            os.path.join(ws, "state", "memory.db"),
            decisions_warn_bytes=100000,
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
        if warning.endswith("; consider archiving"):
            warning += " per C8"
        lines.append("  advisory: %s" % warning)
    lines.append(
        "  refresh: python3 scripts/agents/agents-cli.py sync && "
        "pixi run --manifest-path .agents/pixi.toml -e default memory-index"
    )
    return lines


def _sync():
    # --force keeps the canonical full rewrite of generated host MCP configs;
    # --launchers keeps the materialized AgentsKit MCP launcher scripts fresh.
    rc = _run_agentskit(["sync", "--force", "--launchers"])
    try:
        desc = _resolve_memory_descriptor()
        if desc.get("backend") == "basic-memory" and desc.get("mcp_enabled") and not desc.get("fail_closed"):
            print("[memory] mirror refreshed; next: pixi run --manifest-path .agents/pixi.toml -e default memory-index")
    except Exception:
        pass
    return rc


def _check():
    rc = _run_agentskit(["check"])
    return rc


def _status():
    rc = _run_agentskit(["status"])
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
        git_marker = os.path.join(ROOT, ".git")
        snapshot_git = os.path.join(tmp, ".git")
        if os.path.exists(git_marker) and not os.path.exists(snapshot_git):
            os.symlink(git_marker, snapshot_git)
        env = dict(os.environ)
        env[AGENTSKIT_STAGED_ROOT_ENV] = ROOT
        return subprocess.run([sys.executable, cli, "check"], cwd=tmp, env=env).returncode
    finally:
        shutil.rmtree(tmp, ignore_errors=True)



def _mcp_guard(command, args):
    is_write = command in MCP_WRITE_COMMANDS
    fetch = "--fetch" in args
    while "--fetch" in args:
        args.remove("--fetch")
    if fetch and not is_write:
        print("== agents-cli: FAIL --fetch is accepted only on write commands "
              "(use: mcp setup --fetch) ==", file=sys.stderr)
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
    print("== agents-cli: FAIL " + message, file=sys.stderr)
    return 1


def _mcp_usage_helper():
    override = os.environ.get(AGENTSKIT_DEV_ENV)
    path = override or os.path.join(ROOT, "tools", "AgentsKit", "scripts", "dev.py")
    if not os.path.isabs(path):
        base = os.environ.get("POLYORCH_INVOKED_PWD") or os.getcwd()
        path = os.path.abspath(os.path.join(base, path))
    return path


def _valid_regular_file(path):
    try:
        if os.path.islink(path) or not os.path.isfile(path):
            return False
        return stat.S_ISREG(os.stat(path).st_mode)
    except OSError:
        return False


def _mcp_usage(rest):
    helper = _mcp_usage_helper()
    if not _valid_regular_file(helper):
        print(
            "== [mcp]: usage: missing or invalid AgentsKit dev helper (%s); restore tools/AgentsKit or set POLYORCH_AGENTSKIT_DEV"
            % helper,
            file=sys.stderr,
        )
        return 1
    invoked = os.environ.get("POLYORCH_INVOKED_PWD")
    if invoked and os.path.isdir(invoked):
        try:
            os.chdir(invoked)
        except OSError:
            pass
    argv = [sys.executable, helper, "--repo", ROOT, "mcp", "usage"] + list(rest)
    if os.name != "nt":
        os.execv(sys.executable, argv)
    try:
        return subprocess.run(argv).returncode
    except KeyboardInterrupt:
        return 130


def _mcp_main(rest):
    if not rest:
        rest = ["status"]
    if rest[0] in ("-h", "--help"):
        print(MCP_USAGE.strip())
        print("thin forwarder to the pinned AgentsKit MCP lifecycle helper; "
              "read commands fail closed offline; write commands accept --fetch")
        return 0
    cmd = rest[0]
    action_args = list(rest[1:])
    if cmd not in MCP_SUBCOMMANDS:
        print(MCP_USAGE, file=sys.stderr)
        return 2
    if cmd == "usage":
        return _mcp_usage(action_args)
    guard = _mcp_guard(cmd, action_args)
    if guard is not None:
        return guard
    return _run_agentskit(["mcp", cmd] + action_args)

def main(argv):
    if len(argv) < 2 or argv[1] in ("-h", "--help"):
        print(__doc__.strip())
        return 0
    command = argv[1]
    if command not in SUBCOMMANDS:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    rest = list(argv[2:])
    if command == "mcp":
        return _mcp_main(rest)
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
