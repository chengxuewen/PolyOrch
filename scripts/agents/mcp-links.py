#!/usr/bin/env python3
"""Check / repair the MCP host layer from the canonical .agents/mcp.json.

Single source: <repo>/.agents/mcp.json (schema 2, local-only).
Targets:
  - opencode:  .opencode/opencode.json  mcp{}           (full rewrite; array `command`)
  - project:   .mcp.json                 mcpServers       (mcp-only project target)

Full-object rewrite (N3): on `sync`, the opencode `mcp{}` is REPLACED with the expected set, so a
server removed from the canonical source cannot survive forever. On `check`, any extra key is red.

Exit codes: 0 clean, 1 findings, 2 guard (a write into the canonical tree).
"""

import json
import os
import sys

try:
    import agent_common as ac
except ModuleNotFoundError:  # direct run from scripts/agents/
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import agent_common as ac

PREFIX = "GATE-MCP"


def _json_text(data):
    """Deterministic rendered JSON (same format as agent_common.write_json)."""
    return json.dumps(data, indent=2, ensure_ascii=False) + "\n"


def _enabled_servers():
    data = ac.load_mcp()
    servers = {}
    for name, spec in data.get("servers", {}).items():
        if not isinstance(spec, dict):
            raise ValueError("MCP server %r must be an object" % name)
        if spec.get("enabled"):
            servers[name] = spec
    return servers


def _command_argv(spec):
    cmd = spec.get("command")
    if not cmd:
        raise ValueError("enabled MCP server lacks command")
    if isinstance(cmd, list):
        base = [str(x) for x in cmd]
        return base[:1] + base[1:] + [str(x) for x in (spec.get("args") or [])]
    return [str(cmd)] + [str(x) for x in (spec.get("args") or [])]


def _to_opencode(servers):
    out = {}
    for name, spec in servers.items():
        if spec.get("type") in ("remote", "http") or (
                spec.get("url") and not spec.get("command")):
            out[name] = {"type": "remote", "enabled": True, "url": spec.get("url", "")}
            continue
        item = {"type": "local", "enabled": True, "command": _command_argv(spec)}
        env = spec.get("env")
        if isinstance(env, dict) and env:
            item["environment"] = {str(k): str(v) for k, v in env.items()}
        out[name] = item
    return out


def _to_project(servers):
    out = {}
    for name, spec in servers.items():
        if spec.get("type") in ("remote", "http") or (
                spec.get("url") and not spec.get("command")):
            out[name] = {"type": "remote", "url": spec.get("url", "")}
            continue
        argv = _command_argv(spec)
        item = {"type": "stdio", "command": argv[0], "args": argv[1:]}
        env = spec.get("env")
        if isinstance(env, dict) and env:
            item["env"] = {str(k): str(v) for k, v in env.items()}
        out[name] = item
    return out


def _opencode_path():
    return ac.repo_path(".opencode/opencode.json")


def _project_path():
    return ac.repo_path(".mcp.json")


def _check_opencode():
    path = _opencode_path()
    if not os.path.exists(path):
        print("%s: opencode config missing (%s)" % (PREFIX, os.path.relpath(path, ac.ROOT)))
        return 1
    doc = ac.read_json(path)
    want = _to_opencode(_enabled_servers())
    cur = doc.get("mcp", {})
    if cur != want:
        extra = set(cur) - set(want)
        missing = set(want) - set(cur)
        print("%s: opencode mcp{} drift (extra=%s missing=%s)" % (PREFIX, sorted(extra), sorted(missing)))
        return 1
    print("%s: opencode mcp{} ok" % PREFIX)
    return 0


def _sync_opencode():
    path = _opencode_path()
    if ac.guard_canonical(path):
        print("%s: GUARD refuse write into canonical tree" % PREFIX)
        return 2
    doc = ac.read_json(path) if os.path.exists(path) else {}
    want = _to_opencode(_enabled_servers())
    if doc.get("mcp") == want:
        print("%s: no change" % PREFIX)
        return 0
    doc["mcp"] = want
    ac.write_json(path, doc)
    print("%s: rewrote opencode mcp{}" % PREFIX)
    return 0


def _check_project():
    path = _project_path()
    if not os.path.exists(path):
        print("%s: project .mcp.json missing (run: python3 scripts/agents/agents-cli.py sync)" % PREFIX)
        return 1
    servers = _enabled_servers()
    want = _json_text({"mcpServers": _to_project(servers)})
    if ac.read_text(path) != want:
        print("%s: project .mcp.json drift (run: python3 scripts/agents/agents-cli.py sync)" % PREFIX)
        return 1
    print("%s: project .mcp.json ok" % PREFIX)
    return 0


def _sync_project():
    path = _project_path()
    if ac.guard_canonical(path):
        print("%s: GUARD refuse write into canonical tree" % PREFIX)
        return 2
    servers = _enabled_servers()
    want = _json_text({"mcpServers": _to_project(servers)})
    if os.path.exists(path) and ac.read_text(path) == want:
        print("%s: no change" % PREFIX)
        return 0
    ac.write_text(path, want)
    print("%s: wrote project .mcp.json" % PREFIX)
    return 0


def main(argv):
    if len(argv) < 2:
        print("usage: mcp-links.py sync|check|status")
        return 1
    cmd = argv[1]
    ac.load_targets()
    if cmd == "check":
        return max(_check_opencode(), _check_project())
    if cmd == "sync":
        return max(_sync_opencode(), _sync_project())
    if cmd == "status":
        _check_opencode()
        _check_project()
        return 0
    print("usage: mcp-links.py sync|check|status")
    return 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
