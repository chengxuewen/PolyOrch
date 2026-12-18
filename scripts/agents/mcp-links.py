#!/usr/bin/env python3
"""Check / repair the MCP host layer from the canonical .agents/mcp.json.

Single source: <repo>/.agents/mcp.json  (mcpServers, local-only).
Targets:
  - opencode:  .opencode/opencode.json  mcp{}           (full rewrite; array `command`)
  - project:   .mcp.json                 mcpServers       (mcp-only project target)
Plus an `opencode_extra_mcp` allowlist (host-only remote/disabled entries, e.g. websearch).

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


def _canonical_servers(cfg):
    data = ac.read_json(ac.repo_path(cfg["mcp_source"]))
    return data.get("mcpServers", {})


def _to_opencode(servers):
    """Render canonical servers as an opencode flat mcp{} object.

    The flat `mcp` shape (top-level `mcp: { <name>: {...} }`) uses `enabled`, per the
    opencode config schema (McpLocalConfig / McpRemoteConfig "Enable or disable the
    MCP server on startup"). The newer `mcp.servers` shape uses `disabled`; we do not
    use that shape, so `enabled` is the correct key here.
    """
    out = {}
    for name, spec in servers.items():
        cmd = spec.get("command")
        args = spec.get("args", [])
        if isinstance(cmd, str):
            command = [cmd] + list(args)
        else:
            command = list(cmd) + list(args)
        out[name] = {"type": "local", "enabled": True, "command": command}
    return out


def _expected_opencode(cfg):
    expected = _to_opencode(_canonical_servers(cfg))
    for name, spec in (cfg.get("opencode_extra_mcp") or {}).items():
        expected[name] = spec
    return expected


def _opencode_path(cfg):
    for t in cfg["targets"]:
        if t.get("label") == "opencode":
            return ac.repo_path(t["opencode_file"])
    return ac.repo_path(".opencode/opencode.json")


def _project_path(cfg):
    for t in cfg["targets"]:
        if t.get("label") == "project":
            return ac.repo_path(t["mcp_file"])
    return ac.repo_path(".mcp.json")


def _check_opencode(cfg):
    path = _opencode_path(cfg)
    if not os.path.exists(path):
        print("%s: opencode config missing (%s)" % (PREFIX, os.path.relpath(path, ac.ROOT)))
        return 1
    doc = ac.read_json(path)
    want = _expected_opencode(cfg)
    cur = doc.get("mcp", {})
    if cur != want:
        extra = set(cur) - set(want)
        missing = set(want) - set(cur)
        print("%s: opencode mcp{} drift (extra=%s missing=%s)" % (PREFIX, sorted(extra), sorted(missing)))
        return 1
    print("%s: opencode mcp{} ok" % PREFIX)
    return 0


def _sync_opencode(cfg):
    path = _opencode_path(cfg)
    if ac.guard_canonical(path):
        print("%s: GUARD refuse write into canonical tree" % PREFIX)
        return 2
    doc = ac.read_json(path) if os.path.exists(path) else {}
    want = _expected_opencode(cfg)
    if doc.get("mcp") == want:
        print("%s: no change" % PREFIX)
        return 0
    doc["mcp"] = want
    ac.write_json(path, doc)
    print("%s: rewrote opencode mcp{}" % PREFIX)
    return 0


def _check_project(cfg):
    path = _project_path(cfg)
    if not os.path.exists(path):
        print("%s: project .mcp.json missing (run: python3 scripts/agents/agents-cli.py sync)" % PREFIX)
        return 1
    want = _json_text({"mcpServers": _canonical_servers(cfg)})
    if ac.read_text(path) != want:
        print("%s: project .mcp.json drift (run: python3 scripts/agents/agents-cli.py sync)" % PREFIX)
        return 1
    print("%s: project .mcp.json ok" % PREFIX)
    return 0


def _sync_project(cfg):
    path = _project_path(cfg)
    if ac.guard_canonical(path):
        print("%s: GUARD refuse write into canonical tree" % PREFIX)
        return 2
    want = _json_text({"mcpServers": _canonical_servers(cfg)})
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
    cfg = ac.load_targets()
    cmd = argv[1]
    if cmd == "check":
        return max(_check_opencode(cfg), _check_project(cfg))
    if cmd == "sync":
        return max(_sync_opencode(cfg), _sync_project(cfg))
    if cmd == "status":
        _check_opencode(cfg)
        _check_project(cfg)
        return 0
    print("usage: mcp-links.py sync|check|status")
    return 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))