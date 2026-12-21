#!/usr/bin/env python3
"""Quota gate: parse the fixed table in .agents/rules/common/agents.md and enforce caps.
Skills are report-only (quarterly accounting lives outside this script)."""
import argparse, json, pathlib, re, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent


def parse_caps(path):
    if not path.is_file():
        return {}
    section = re.search(r"## Role Roster and Quotas.*?(?=\n## |\Z)", path.read_text(encoding="utf-8"), re.S)
    caps = {}
    if section:
        for line in section.group(0).splitlines():
            m = re.match(r"^\|\s*([^|]+?)\s*\|\s*(\d+)\s*\|", line)
            if m:
                caps[m.group(1).strip().lower()] = int(m.group(2))
    return caps


def count_roles(root):
    d = root / ".agents/agents"
    return len([p for p in d.glob("*.md") if p.is_file()]) if d.is_dir() else 0


def count_mcp(root):
    p = root / ".agents/mcp.json"
    if not p.is_file():
        return 0
    data = json.loads(p.read_text(encoding="utf-8"))
    if data.get("schema") != 2:
        raise ValueError(".agents/mcp.json must be schema 2")
    return sum(1 for spec in data.get("servers", {}).values()
               if isinstance(spec, dict) and spec.get("enabled"))


def count_teams(root):
    out = {}
    d = root / ".agents/teams"
    if not d.is_dir():
        return out
    for p in sorted(d.glob("*.md")):
        if p.name == "routing.md":
            continue
        text = p.read_text(encoding="utf-8")
        m = re.search(r"## Members[^\n]*\n(.*?)(?=\n## |\Z)", text, re.S)
        out[p.name] = len(re.findall(r"^-\s+`?[a-z0-9-]+`?", m.group(1), re.M)) if m else 0
    return out


def count_skills(root):
    d = root / ".agents/skills"
    return len([p for p in d.glob("*/SKILL.md") if p.is_file()]) if d.is_dir() else 0


def run(root):
    fails = []
    caps = parse_caps(root / ".agents/rules/common/agents.md")
    if not caps:
        return 1, ["quota table missing/unparseable in rules/common/agents.md"]
    roles = count_roles(root)
    mcp = count_mcp(root)
    teams = count_teams(root)
    skills = count_skills(root)
    cap_roles = next((v for k, v in caps.items() if "role" in k), None)
    cap_mcp = next((v for k, v in caps.items() if "mcp" in k), None)
    cap_team = next((v for k, v in caps.items() if "team" in k), None)
    if cap_roles is not None and roles > cap_roles:
        fails.append("roles %d > cap %d" % (roles, cap_roles))
    if cap_mcp is not None and mcp > cap_mcp:
        fails.append("MCP servers %d > cap %d" % (mcp, cap_mcp))
    for name, n in teams.items():
        if cap_team is not None and n > cap_team:
            fails.append("team %s has %d members > cap %d" % (name, n, cap_team))
    print("QUOTAS roles=%d/%s mcp=%d/%s teams=%s skills=%d (report-only)"
          % (roles, cap_roles, mcp, cap_mcp, teams, skills))
    return len(fails), fails


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-quotas-") as tmp:
        t = pathlib.Path(tmp)
        (t / ".agents/rules/common").mkdir(parents=True)
        (t / ".agents/agents").mkdir(parents=True)
        (t / ".agents/rules/common/agents.md").write_text(
            "## Role Roster and Quotas\n\n| Asset | Cap |\n|---|---|\n| role files | 1 |\n", encoding="utf-8")
        (t / ".agents/agents/a.md").write_text("role\n", encoding="utf-8")
        (t / ".agents/agents/b.md").write_text("role\n", encoding="utf-8")
        fails, _ = run(t)
        if fails == 0:
            print("check-quotas self-test FAIL: over-cap roles accepted"); return 1
        (t / ".agents/agents/b.md").unlink()
        fails, _ = run(t)
        if fails:
            print("check-quotas self-test FAIL: clean tree rejected"); return 1
        print("check-quotas self-test ok: over-cap red, clean green")
        return 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=str(ROOT))
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    fails, msgs = run(pathlib.Path(args.root))
    for m in msgs:
        print("CHECK-QUOTAS FAIL: " + m)
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
