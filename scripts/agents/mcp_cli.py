#!/usr/bin/env python3
"""mcp_cli.py -- thin forwarding entrypoint for MCP lifecycle commands.

Subcommands: list | status | pins | setup [--force] | sync [--force] | index |
usage | enable <name> | disable <name>. With no arguments defaults to status.
Read commands (list/status/pins/usage) are offline/read-only; write commands
(setup/sync/index/enable/disable) are explicit writes and accept the host guard
flag --fetch (stripped before forwarding) to force the pinned AgentsKit update.
Unknown subcommands exit 2.

All lifecycle behavior is forwarded to the pinned tools/AgentsKit helper
(`mcp list|status|pins|setup|sync|index|enable|disable`); version pins
(`scripts/agents/mcp-servers.json`) and `.agents/mcp.json` launcher/config data
stay host-owned. `mcp usage` keeps its frozen thin-forwarder contract: it
forwards to the pinned AgentsKit helper (`--repo ROOT mcp usage ...`), propagates
upstream exit codes/help, and a missing/invalid helper prints a fixed error and
exits 1 even with JSON/help output. POLYORCH_AGENTSKIT_DEV is the explicit test/dev
helper override; the in-repo guard verifies the AgentsKit submodule marker and
pin (docs/governance/agentskit-status.json) and fails closed offline for read
commands. Write commands auto-initialize a missing submodule; AGENTS_KIT_FORBID_DEV=1
refuses the dev override.
"""

import json
import os
import stat
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
AGENTSKIT_DEV_ENV = "POLYORCH_AGENTSKIT_DEV"
AGENTSKIT_ROOT_ENV = "POLYORCH_AGENTSKIT_ROOT"
AGENTSKIT_FORBID_DEV_ENV = "AGENTS_KIT_FORBID_DEV"
BOOTSTRAP_HINT = "run ./polyorch.sh agents sync or git submodule update --init --recursive"
READ_COMMANDS = ("list", "status", "pins", "usage")
WRITE_COMMANDS = ("setup", "sync", "index", "enable", "disable")
SUBCOMMANDS = READ_COMMANDS + WRITE_COMMANDS


def _guard_root():
    return os.environ.get(AGENTSKIT_ROOT_ENV) or ROOT


def _agentskit_dev():
    override = os.environ.get(AGENTSKIT_DEV_ENV)
    if override:
        return override
    return os.path.join(_guard_root(), "tools", "AgentsKit", "scripts", "dev.py")


def _pin_check():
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
        print("== mcp-cli: FAIL submodule initialization failed ==", file=sys.stderr)
        detail = (proc.stdout + proc.stderr).strip()
        if detail:
            print(detail, file=sys.stderr)
        return False
    return True


def _guard(command, args):
    is_write = command in WRITE_COMMANDS
    fetch = "--fetch" in args
    while "--fetch" in args:
        args.remove("--fetch")
    if fetch and not is_write:
        print("== mcp-cli: FAIL --fetch is accepted only on write commands "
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
    print("== mcp-cli: FAIL " + message, file=sys.stderr)
    return 1


def _forward(command, rest):
    dev = _agentskit_dev()
    if not os.path.exists(dev):
        print("== mcp-cli: FAIL missing required AgentsKit dev helper (%s) ==" % dev, file=sys.stderr)
        return 1
    argv = [sys.executable, dev, "--repo", ROOT, "mcp", command] + list(rest)
    return subprocess.run(argv, cwd=ROOT).returncode


def _usage_helper():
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


def cmd_usage(rest):
    helper = _usage_helper()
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


def main(argv):
    if len(argv) > 1 and argv[1] in ("-h", "--help"):
        print(__doc__.strip())
        return 0
    cmd = argv[1] if len(argv) > 1 else "status"
    rest = list(argv[2:])
    if cmd not in SUBCOMMANDS:
        print("usage: mcp_cli.py list|status|pins|setup [--force]|sync [--force]|index|usage|enable <name>|disable <name>",
              file=sys.stderr)
        return 2
    if cmd == "usage":
        return cmd_usage(rest)
    guard = _guard(cmd, rest)
    if guard is not None:
        return guard
    return _forward(cmd, rest)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
