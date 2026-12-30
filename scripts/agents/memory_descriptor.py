#!/usr/bin/env python3
"""Resolve the configured memory MCP descriptor from AgentsKit plus PolyOrch policy.

Read-only: imports the pure upstream descriptor API, never runs an engine, reads a
database, or touches the network/cache. Consumers (gates, probe, status, hints) use
this module instead of duplicating backend/server parsing.
"""

from __future__ import annotations

import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
POLICY_PATH = os.path.join(HERE, "memory-env-policy.json")


class DescriptorError(RuntimeError):
    pass


def load_policy(path=None):
    path = path or POLICY_PATH
    with open(path, encoding="utf-8") as handle:
        data = json.load(handle)
    if data.get("schema") != 1 or data.get("backend") != "basic-memory":
        raise DescriptorError("unsupported memory env policy schema/backend")
    for key in ("version", "registry_alias", "server", "forced_env", "allow_env", "path_defaults"):
        if key not in data:
            raise DescriptorError("memory env policy missing %s" % key)
    return data


def _targets_path(repo_root):
    return os.path.join(repo_root, ".agents", "targets.json")


def _upstream_spec(repo_root):
    kit = os.path.join(repo_root, "tools", "AgentsKit")
    if kit not in sys.path:
        sys.path.insert(0, kit)
    from agents_kit import memory as upstream_memory  # noqa: E402

    targets = _targets_path(repo_root)
    raw = {}
    present = False
    if os.path.isfile(targets):
        with open(targets, encoding="utf-8") as handle:
            data = json.load(handle)
        present = "memory" in data
        raw = data.get("memory")
    spec = upstream_memory.parse_memory_config(raw, present=present)
    return upstream_memory, spec


def resolve(repo_root=None, policy_path=None):
    repo_root = os.path.abspath(repo_root or ROOT)
    policy = load_policy(policy_path)
    upstream_memory, spec = _upstream_spec(repo_root)
    base = upstream_memory.memory_descriptor(spec)
    server = base.get("server_name", "")
    alias = base.get("registry_alias", "")
    problems = []
    if base.get("backend") == "basic-memory":
        if base.get("version") != policy["version"]:
            problems.append(
                "basic-memory version %s != pinned %s" % (base.get("version"), policy["version"])
            )
        if not base.get("supported"):
            problems.append(base.get("reason") or "unsupported memory backend")
        tools = list(base.get("read_only_tools") or [])
        expected = list(
            upstream_memory.SUPPORTED_MEMORY_TOOLS.get(policy["version"], ())
        )
        if tools != expected or len(tools) != 11:
            problems.append("read-only tool allowlist drift")
        if alias != policy["registry_alias"]:
            problems.append("registry alias mismatch")
    elif base.get("backend") in ("markdown", "none"):
        if base.get("mcp_enabled"):
            problems.append("non-MCP backend reports mcp_enabled")
    else:
        problems.append(base.get("reason") or "unsupported memory backend")
    result = dict(base)
    result.update(
        {
            "repo": repo_root,
            "policy_path": os.path.abspath(policy_path or POLICY_PATH),
            "policy": policy,
            "problems": problems,
            "fail_closed": bool(problems),
            "server_name": server,
            "registry_alias": alias,
        }
    )
    return result


def main(argv):
    repo = ROOT
    as_json = False
    args = list(argv[1:])
    while args:
        item = args.pop(0)
        if item == "--json":
            as_json = True
        elif item == "--repo" and args:
            repo = os.path.abspath(args.pop(0))
        elif item == "--server":
            as_json = False
        elif item == "--help" or item == "-h":
            print("usage: memory_descriptor.py [--repo PATH] [--json|--server]")
            return 0
        else:
            print("memory_descriptor.py: unknown argument %s" % item, file=sys.stderr)
            return 2
    try:
        data = resolve(repo)
    except (DescriptorError, ValueError, OSError) as exc:
        print("memory_descriptor: %s" % exc, file=sys.stderr)
        return 2
    if data["fail_closed"]:
        for problem in data["problems"]:
            print("memory_descriptor: fail-closed: %s" % problem, file=sys.stderr)
        return 1
    if as_json:
        print(json.dumps(data, sort_keys=True, indent=2))
        return 0
    print(data.get("server_name") or "")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
