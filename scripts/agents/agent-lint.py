#!/usr/bin/env python3
"""agent-lint.py -- validate role files and team files keep their contract shape.

Roles (.agents/agents/*.md):
  - frontmatter carries name, description, mode, tools, model;
  - the body carries a `My acceptance:` line (the one acceptance nobody else can sign);
  - a role may be marked DEFERRED (written, not mounted) -- that is legal, not a finding.

Teams (.agents/teams/*.md):
  - every member named in a `## Members` list is an existing role (basename of a role file).

Exit 0 clean, 1 findings.
"""

import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ROLES = os.path.join(ROOT, ".agents", "agents")
TEAMS = os.path.join(ROOT, ".agents", "teams")
ROLE_REQUIRED = ("name", "description", "mode", "tools", "model")


def _roles():
    if not os.path.isdir(ROLES):
        return []
    return sorted(f[:-3] for f in os.listdir(ROLES) if f.endswith(".md"))


def _frontmatter(text):
    m = re.match(r"^---\s*\n(.*?)\n---", text, re.S)
    fm = {}
    if not m:
        return fm
    for line in m.group(1).splitlines():
        km = re.match(r"^([a-zA-Z_]+):\s*(.*)$", line)
        if km:
            fm[km.group(1)] = km.group(2).strip()
    return fm


def _list_value(value):
    value = (value or "").strip()
    if value.startswith("[") and value.endswith("]"):
        value = value[1:-1]
    return [part.strip().strip('"').strip("'") for part in value.split(",") if part.strip()]


def main():
    findings = 0
    roles = _roles()
    for role in roles:
        text = open(os.path.join(ROLES, role + ".md"), encoding="utf-8").read()
        fm = _frontmatter(text)
        for key in ROLE_REQUIRED:
            if key not in fm:
                print("agent-lint: role %s missing frontmatter `%s`" % (role, key)); findings += 1
        if fm.get("name") and fm["name"] != role:
            print("agent-lint: role %s name mismatch (%s)" % (role, fm["name"])); findings += 1
        if "My acceptance:" not in text:
            print("agent-lint: role %s has no `My acceptance:` line" % role); findings += 1

    if os.path.isdir(TEAMS):
        for team in sorted(f for f in os.listdir(TEAMS) if f.endswith(".md")):
            text = open(os.path.join(TEAMS, team), encoding="utf-8").read()
            fm = _frontmatter(text)
            members = set(_list_value(fm.get("members", "")))
            if fm.get("lead"):
                members.add(fm["lead"].strip())
            members.update(re.findall(r"^- `([a-z0-9-]+)`", text, re.M))
            for member in sorted(members):
                if member not in roles:
                    print("agent-lint: team %s names absent role `%s`" % (team, member)); findings += 1

    if findings == 0:
        print("agent-lint: %d role(s), teams ok, 0 finding(s)" % len(roles))
        return 0
    print("agent-lint: %d finding(s)" % findings)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())