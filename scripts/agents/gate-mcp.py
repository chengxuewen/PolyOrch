#!/usr/bin/env python3
"""gate-mcp.py -- the two-way server<->rule lock (tool-routing.md).

- A local server present in .agents/mcp.json requires .agents/rules/common/tool-routing.md to name it.
- A rule naming a server requires it to be in .agents/mcp.json or the descriptor-resolved
  derived memory server (from .agents/targets.json; never required in .agents/mcp.json).
- If memory MCP is disabled/unsupported, the rule must not claim an active memory MCP.
- The rule must be mounted in .opencode/opencode.json instructions[].
Exit 0 clean, 1 findings.
"""

import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
MCP = os.path.join(ROOT, ".agents", "mcp.json")
RULE = os.path.join(ROOT, ".agents", "rules", "common", "tool-routing.md")
OPENCODE = os.path.join(ROOT, ".opencode", "opencode.json")

if HERE not in sys.path:
    sys.path.insert(0, HERE)
import memory_descriptor  # noqa: E402


def _word_present(name, text):
    return bool(re.search(r"(?<![A-Za-z0-9._-])%s(?![A-Za-z0-9._-])" % re.escape(name), text))


def main():
    findings = 0
    config = json.load(open(MCP, encoding="utf-8"))
    if config.get("schema") != 2 or "mcpServers" in config:
        print("gate-mcp: .agents/mcp.json is not schema 2")
        return 1
    servers = {name for name, spec in config.get("servers", {}).items()
               if isinstance(spec, dict) and spec.get("enabled")}
    rule_text = open(RULE, encoding="utf-8").read() if os.path.exists(RULE) else ""
    instructions = []
    if os.path.exists(OPENCODE):
        instructions = json.load(open(OPENCODE, encoding="utf-8")).get("instructions", [])

    try:
        desc = memory_descriptor.resolve(ROOT)
    except Exception as exc:  # fail-closed
        print("gate-mcp: memory descriptor failed: %s" % exc)
        return 1
    if desc.get("fail_closed"):
        for problem in desc.get("problems", []):
            print("gate-mcp: memory descriptor fail-closed: %s" % problem)
        findings += 1
    active_memory = bool(
        desc.get("supported")
        and desc.get("mcp_enabled")
        and desc.get("server_name")
    )
    allowed = set(servers)
    if active_memory:
        allowed.add(desc["server_name"])
        if desc.get("registry_alias"):
            allowed.add(desc["registry_alias"])

    routed = set(re.findall(r"\blocal-[a-z0-9-]+\b", rule_text))
    routed.update(re.findall(r'tools\["([A-Za-z0-9][A-Za-z0-9._-]*)"\]', rule_text))
    if active_memory and _word_present(desc["server_name"], rule_text):
        routed.add(desc["server_name"])
    if active_memory and desc.get("registry_alias") and _word_present(desc["registry_alias"], rule_text):
        routed.add(desc["registry_alias"])

    for name in sorted(allowed):
        if active_memory and name == desc.get("registry_alias") and _word_present(desc["server_name"], rule_text):
            continue
        if not _word_present(name, rule_text):
            print("gate-mcp: %s is active but absent from tool-routing.md" % name)
            findings += 1
    for name in sorted(routed):
        if name not in allowed:
            if name.startswith("local-memory-"):
                print("gate-mcp: tool-routing.md names inactive/unsupported memory server %s" % name)
            else:
                print("gate-mcp: tool-routing.md names %s but it is absent from mcp.json/descriptor" % name)
            findings += 1

    if not any(i.endswith("tool-routing.md") for i in instructions):
        print("gate-mcp: tool-routing.md is not mounted in opencode instructions[] (dead rule)")
        findings += 1

    if findings == 0:
        extra = " + memory %s" % desc.get("server_name") if active_memory else ""
        print("gate-mcp: ok -- %d mcp.json server(s)%s locked to the routing rule"
              % (len(servers), extra))
        return 0
    print("gate-mcp: %d finding(s)" % findings)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
