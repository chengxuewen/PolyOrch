#!/usr/bin/env python3
"""gate-mcp.py -- the two-way server<->rule lock (tool-routing.md).

- A local server present in .agents/mcp.json requires .agents/rules/common/tool-routing.md to exist
  and carry that server's name.
- A rule naming a server requires the server to exist in .agents/mcp.json.
- The rule must be mounted in .opencode/opencode.json instructions[] (a rule never loaded is dead).
Exit 0 clean, 1 findings.
"""

import json
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
MCP = os.path.join(ROOT, ".agents", "mcp.json")
RULE = os.path.join(ROOT, ".agents", "rules", "common", "tool-routing.md")
OPENCODE = os.path.join(ROOT, ".opencode", "opencode.json")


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

    rule_names = set(re.findall(r"\blocal-[a-z0-9-]+\b", rule_text))
    for name in sorted(set(servers) | rule_names):
        present = name in servers
        in_rule = name in rule_names
        if present and not in_rule:
            print("gate-mcp: %s in mcp.json but absent from tool-routing.md" % name); findings += 1
        if in_rule and not present:
            print("gate-mcp: tool-routing.md names %s but it is absent from mcp.json" % name); findings += 1

    if not any(i.endswith("tool-routing.md") for i in instructions):
        print("gate-mcp: tool-routing.md is not mounted in opencode instructions[] (dead rule)"); findings += 1

    if findings == 0:
        print("gate-mcp: ok -- %d server(s) locked to the routing rule" % len(servers))
        return 0
    print("gate-mcp: %d finding(s)" % findings)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())