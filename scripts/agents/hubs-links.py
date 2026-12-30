#!/usr/bin/env python3
"""Generate / verify the hub files and marked regions from `.agents/` (D236/C4).

Owned surface:
  - AGENTS.md marked regions `polyorch-skills` (skill frontmatter) and
    `polyorch-memory` (decision archive compact digest); narrative outside the
    markers is hand-authored; AgentsKit owns the separate `agents-memory` and
    `agents-mcp` regions;
  - CONSTRAINTS.md full file from `.agents/templates/CONSTRAINTS.md` + `scripts/check.sh --list`;
  - SKILL.md full file from `.agents/templates/SKILL.md` + `.agents/skills/*/SKILL.md`.

Single source: `<repo>/.agents` (plus `scripts/check.sh --list` for the gate census).
Exit codes: 0 clean, 1 findings, 2 guard (a write into the canonical tree).
"""

import os
import re
import subprocess
import sys
import textwrap
from pathlib import Path

try:
    import agent_common as ac
except ModuleNotFoundError:  # direct run from scripts/agents/
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import agent_common as ac

_SCRIPTS_DIR = os.path.join(ac.ROOT, "scripts")
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)
import decisions_archive  # noqa: E402

PREFIX = "GATE-HUBS"

AGENTS_SKILLS_BEGIN = "<!-- BEGIN:polyorch-skills -->"
AGENTS_SKILLS_END = "<!-- END:polyorch-skills -->"
AGENTS_MEMORY_BEGIN = "<!-- BEGIN:polyorch-memory -->"
AGENTS_MEMORY_END = "<!-- END:polyorch-memory -->"
CONSTRAINTS_BEGIN = "<!-- BEGIN:check-legs -->"
CONSTRAINTS_END = "<!-- END:check-legs -->"
SKILLS_BEGIN = "<!-- BEGIN:skill-registry -->"
SKILLS_END = "<!-- END:skill-registry -->"

SKILLS_LIMIT = 90
REGISTRY_LIMIT = 110
_FM = re.compile(r"^---\s*\n(.*?)\n---", re.S)
_CJK = re.compile(r"[\u3000-\u303f\u3400-\u4dbf\u4e00-\u9fff\uff00-\uffef]+")


def _frontmatter(text):
    m = _FM.match(text)
    if not m:
        return {}
    fm = {}
    for line in m.group(1).splitlines():
        km = re.match(r"^([a-zA-Z_-]+):\s*(.*)$", line)
        if not km:
            continue
        key, val = km.group(1), km.group(2).strip()
        if key == "description" and val[:1] in ("'", '"'):
            quote = val[0]
            body = val[1:]
            out = []
            i = 0
            while i < len(body):
                c = body[i]
                if quote == '"' and c == "\\" and i + 1 < len(body):
                    out.append(body[i + 1]); i += 2; continue
                if c == quote:
                    if quote == "'" and body[i + 1:i + 2] == "'":
                        out.append("'"); i += 2; continue
                    break
                out.append(c); i += 1
            fm[key] = "".join(out)
        else:
            fm[key] = val.split(" #", 1)[0].strip()
    return fm


def _summary(text, limit):
    """English-only compact summary for the generated hubs (triggers stay in SKILL.md)."""
    text = _CJK.sub("", text or "")
    text = re.sub(r"\s{2,}", " ", text).strip()
    text = text.lstrip("-" + chr(0x2014) + chr(0x2013) + ":" + chr(0xFF1A) + "| ")
    if ". " in text:
        text = text.split(". ", 1)[0] + "."
    if text:
        text = text[0].upper() + text[1:]
    if len(text) > limit:
        text = text[: limit - 3].rstrip() + "..."
    return text


def _skill_rows(cfg, limit):
    root = ac.repo_path(".agents/skills")
    rows = []
    if not os.path.isdir(root):
        return rows
    for name in sorted(os.listdir(root)):
        path = os.path.join(root, name, "SKILL.md")
        if not os.path.isfile(path):
            continue
        fm = _frontmatter(ac.read_text(path))
        rows.append((fm.get("name") or name, _summary(fm.get("description", ""), limit)))
    return rows


def _render_region(begin, end, inner):
    return begin + "\n" + inner.rstrip("\n") + "\n" + end


def render_agents_skills(cfg):
    rows = _skill_rows(cfg, SKILLS_LIMIT)
    lines = [
        "## SKILL DIRECTORY (%d skills; triggers in .agents/skills/TRIGGERS.md)" % len(rows),
        "",
        "| Skill | Purpose |",
        "|---|---|",
    ]
    for name, purpose in rows:
        lines.append("| `%s` | %s |" % (name, purpose.replace("|", "\\|")))
    return _render_region(AGENTS_SKILLS_BEGIN, AGENTS_SKILLS_END, "\n".join(lines))


def render_digest(root):
    root = Path(root)
    entries = []
    for f in decisions_archive.decision_files(root):
        for n, title, _ in decisions_archive.parse_decisions_text(
                f.read_text(encoding="utf-8")):
            entries.append((n, f))
    ids = sorted(n for n, _ in entries)
    if not ids:
        latest = 0
        first_id = last_id = 0
    else:
        latest = ids[-1]
        first_id, last_id = ids[0], ids[-1]
    chunks = decisions_archive.chunk_files(root)
    active_ids = []
    ap = decisions_archive.active_path(root)
    if ap.is_file():
        active_ids = [n for n, _, _ in decisions_archive.parse_decisions_text(
            ap.read_text(encoding="utf-8"))]
    chunks_label = ("%d verbatim chunks (D%d-D%d)" % (
        len(chunks), decisions_archive.parse_decisions_text(
            chunks[0].read_text(encoding="utf-8"))[0][0] if chunks else 0,
        decisions_archive.parse_decisions_text(
            chunks[-1].read_text(encoding="utf-8"))[-1][0] if chunks else 0))
    active_label = ("active tail D%d-D%d" % (min(active_ids), max(active_ids))
                    if active_ids else "active tail empty")
    body = [
        "## MEMORY DIGEST (generated summary; full text on demand)",
        "",
        "- D%d: latest decision (see [`.agents/memorys/decisions.md`](.agents/memorys/decisions.md) and [`.agents/memorys/decisions/INDEX.md`](.agents/memorys/decisions/INDEX.md))" % latest,
        "- Corpus: %d D entries (D%d-D%d); %s + %s; full history via `.agents/memorys/decisions/INDEX.md`." % (len(ids), first_id, last_id, chunks_label, active_label),
        "- Read on demand: `.agents/memorys/pitfalls.md`, `.agents/memorys/backlog.md`, full decisions history via chunks/INDEX only.",
    ]
    return _render_region(AGENTS_MEMORY_BEGIN, AGENTS_MEMORY_END, "\n".join(body))


def _template(cfg, name):
    return ac.repo_path(os.path.join(".agents/templates", name))


def _render_skill_registry(cfg):
    rows = _skill_rows(cfg, REGISTRY_LIMIT)
    lines = ["| Skill | Purpose |", "|---|---|"]
    for name, purpose in rows:
        lines.append("| `%s` | %s |" % (name, purpose.replace("|", "\\|")))
    path = _template(cfg, "SKILL.md")
    if not os.path.isfile(path):
        raise RuntimeError("template missing: %s" % path)
    tmpl = ac.read_text(path)
    return _replace_region(tmpl, SKILLS_BEGIN, SKILLS_END, "\n".join(lines), "SKILL.md template")


def _check_legs(root):
    script = os.path.join(str(root), "scripts", "check.sh")
    if not os.path.isfile(script):
        raise RuntimeError("scripts/check.sh missing")
    proc = subprocess.run(["bash", script, "--list"], cwd=str(root),
                          stdin=subprocess.DEVNULL, capture_output=True, text=True)
    if proc.returncode != 0:
        raise RuntimeError("scripts/check.sh --list failed")
    legs = [line.strip() for line in proc.stdout.splitlines() if line.strip()]
    if not legs:
        raise RuntimeError("scripts/check.sh --list returned no legs")
    return legs


def _render_constraints(root, cfg):
    legs = _check_legs(root)
    inner = textwrap.fill(", ".join(legs), width=88,
                           break_long_words=False, break_on_hyphens=False)
    path = _template(cfg, "CONSTRAINTS.md")
    if not os.path.isfile(path):
        raise RuntimeError("template missing: %s" % path)
    tmpl = ac.read_text(path)
    return _replace_region(tmpl, CONSTRAINTS_BEGIN, CONSTRAINTS_END,
                           inner, "CONSTRAINTS.md template")


def _replace_region(text, begin, end, inner, label):
    if text.count(begin) != 1 or text.count(end) != 1:
        raise RuntimeError("%s generated markers missing/duplicate" % label)
    b = text.index(begin)
    e = text.index(end, b) + len(end)
    return text[:b] + _render_region(begin, end, inner) + text[e:]


def _expected(cfg):
    root = Path(ac.ROOT)
    agents = root / "AGENTS.md"
    if not agents.is_file():
        raise RuntimeError("AGENTS.md missing")
    agents_text = agents.read_text(encoding="utf-8")
    regions = []
    for begin, end, expected, label in [
        (AGENTS_SKILLS_BEGIN, AGENTS_SKILLS_END, render_agents_skills(cfg),
         "AGENTS.md skills directory"),
        (AGENTS_MEMORY_BEGIN, AGENTS_MEMORY_END, render_digest(root),
         "AGENTS.md memory digest"),
    ]:
        if agents_text.count(begin) != 1 or agents_text.count(end) != 1:
            raise RuntimeError("%s markers missing/duplicate" % label)
        b = agents_text.index(begin)
        e = agents_text.index(end, b) + len(end)
        regions.append((label, b, e, agents_text[b:e], expected))
    return agents, agents_text, regions, {
        "CONSTRAINTS.md": _render_constraints(root, cfg),
        "SKILL.md": _render_skill_registry(cfg),
    }


def _run(cfg, command):
    root = Path(ac.ROOT)
    try:
        agents, agents_text, regions, files = _expected(cfg)
    except RuntimeError as exc:
        print("%s: %s" % (PREFIX, exc))
        return 1
    findings = 0
    for label, _b, _e, current, expected in regions:
        if current != expected:
            findings += 1
            if command == "check":
                print("%s: %s stale (run: python3 scripts/agents/agents-cli.py sync)" % (PREFIX, label))
    for rel, expected in files.items():
        path = root / rel
        if not path.is_file():
            findings += 1
            if command == "check":
                print("%s: %s missing (run: python3 scripts/agents/agents-cli.py sync)" % (PREFIX, rel))
        elif path.read_text(encoding="utf-8") != expected:
            findings += 1
            if command == "check":
                print("%s: %s drift (run: python3 scripts/agents/agents-cli.py sync)" % (PREFIX, rel))

    if command == "check":
        if findings:
            print("%s: %d finding(s)" % (PREFIX, findings))
            return 1
        print("%s: AGENTS regions, CONSTRAINTS.md, SKILL.md ok (%d skills)"
              % (PREFIX, len(_skill_rows(cfg, SKILLS_LIMIT))))
        return 0
    if command == "status":
        print("%s: %d finding(s)" % (PREFIX, findings))
        return 0

    # sync: rewrite only drifted generated regions/files, never sources under .agents/
    new_agents = agents_text
    for _label, b, e, current, expected in reversed(regions):
        if current != expected:
            new_agents = new_agents[:b] + expected + new_agents[e:]
    changed = 0
    if new_agents != agents_text:
        if ac.guard_canonical(str(agents)):
            print("%s: GUARD refuse write into canonical tree" % PREFIX)
            return 2
        ac.write_text(str(agents), new_agents)
        changed += 1
        print("%s: rewrote AGENTS.md generated region(s)" % PREFIX)
    for rel, expected in files.items():
        path = root / rel
        current = path.read_text(encoding="utf-8") if path.is_file() else None
        if current == expected:
            continue
        if ac.guard_canonical(str(path)):
            print("%s: GUARD refuse write into canonical tree" % PREFIX)
            return 2
        ac.write_text(str(path), expected)
        changed += 1
        print("%s: wrote %s" % (PREFIX, rel))
    if changed == 0:
        print("%s: no change" % PREFIX)
    return 0


def main(argv):
    cfg = ac.load_targets()
    command = argv[1] if len(argv) > 1 else "check"
    if command not in ("check", "sync", "status"):
        print("usage: hubs-links.py check|sync|status")
        return 1
    return _run(cfg, command)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
