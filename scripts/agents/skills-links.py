#!/usr/bin/env python3
"""Check / repair the skill activation layer + TRIGGERS ownership.

Single source: <repo>/.agents/skills/<name>/SKILL.md  (the only editable copy).
Validation:
  - each skill dir has SKILL.md with `name:` frontmatter equal to the dir name;
  - each skill dir has a non-empty `description:`;
  - TRIGGERS.md names every mounted skill exactly once as an owner, and names no
    skill that is absent (one owning skill per intent row).

Delivery (`skills_delivery` per target): `native` = host reads `.agents/skills` itself
(opencode); no symlink layer is generated.

Exit codes: 0 clean, 1 findings, 2 guard.
"""

import os
import re
import sys

try:
    import agent_common as ac
except ModuleNotFoundError:
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import agent_common as ac

PREFIX = "GATE-SKILLS"
# Slash-command references allowed because they live outside .agents/skills (host/plugin
# commands or documented compatibility aliases), not project skill dirs.
_SLASH_ALLOW = {"ponytail-audit", "ponytail-review", "review-hardcode"}
_SLASH_SKILL_RE = re.compile(r"`/([a-z][a-z0-9]*(?:-[a-z0-9]+)+)`")


def _slash_skill_refs(text):
    return _SLASH_SKILL_RE.findall(text)


def _skills_root(cfg):
    return ac.repo_path(cfg["skills_root"])


def _skill_names(root):
    if not os.path.isdir(root):
        return []
    return sorted(
        d for d in os.listdir(root)
        if os.path.isdir(os.path.join(root, d)) and os.path.exists(os.path.join(root, d, "SKILL.md"))
    )


def _frontmatter(path):
    try:
        text = ac.read_text(path)
    except OSError:
        return {}
    m = re.match(r"^---\s*\n(.*?)\n---", text, re.S)
    if not m:
        return {}
    fm = {}
    for line in m.group(1).splitlines():
        km = re.match(r"^([a-zA-Z_]+):\s*(.+)$", line)
        if km:
            val = km.group(2).strip().strip('"').strip("'")
            fm[km.group(1)] = val
    return fm


# YAML double-quoted escapes (yaml.org/spec/1.2.2/#57-escaped-characters). Anything else
# after a backslash is a parse error for a strict YAML reader -- which is what the host is.
_DQ_ESCAPES = set('0abtnvfre "/\\N_LP \
xU')


def _strict_errors(text):
    """Frontmatter errors a strict YAML reader rejects but the lenient regex above accepts.

    Covers the shapes this repo writes: single-line `key: value` with a bare, single- or
    double-quoted value, optionally followed by a comment. Not a YAML parser.
    """
    import re

    m = re.match(r"^---\s*\n(.*?)\n---", text, re.S)
    if not m:
        return ["no `---` frontmatter block"]
    errors = []
    for line in m.group(1).splitlines():
        km = re.match(r"^([a-zA-Z_-]+):\s*(.*)$", line)
        if not km or not km.group(2):
            continue
        key, val = km.group(1), km.group(2)
        if val[0] not in "\"'":
            continue
        quote = val[0]
        body = val[1:]
        i = 0
        closed = False
        while i < len(body):
            c = body[i]
            if quote == '"' and c == "\\":
                if i + 1 >= len(body) or body[i + 1] not in _DQ_ESCAPES:
                    errors.append("%s: invalid escape `\\%s` in a double-quoted value"
                                  % (key, body[i + 1] if i + 1 < len(body) else ""))
                i += 2
                continue
            if c == quote:
                if quote == "'" and body[i + 1:i + 2] == "'":
                    i += 2
                    continue
                closed = True
                break
            i += 1
        if not closed:
            errors.append("%s: unterminated %s-quoted value" % (key, "double" if quote == '"' else "single"))
    return errors


def _triggers_owners(text):
    """Extract the owning skill of each TRIGGERS table row (the backticked cell before the hand-off)."""
    owners = []
    for line in text.splitlines():
        if not line.startswith("|"):
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) < 3:
            continue
        # owning skill is the 3rd cell (Intent | Trigger phrases | Owning skill | Hand-off)
        m = re.search(r"`([a-z0-9-]+)`", cells[2])
        if m:
            owners.append(m.group(1))
    return owners


MAX_DESC = 1024
MAX_LINES = 800
_AT_REF_RE = re.compile(r"@((?:\./)?[A-Za-z0-9_][A-Za-z0-9_./-]*\.(?:md|py|sh|json|toml|yaml|yml|cjs|mjs|js|ts|txt))")


def _check(cfg):
    root = _skills_root(cfg)
    names = _skill_names(root)
    findings = 0
    for name in names:
        skill_path = os.path.join(root, name, "SKILL.md")
        text = ac.read_text(skill_path)
        fm = _frontmatter(skill_path)
        for err in _strict_errors(text):
            # A strict YAML reader (the host) drops the whole skill on these; PIT-11.
            print("%s: %s/SKILL.md %s" % (PREFIX, name, err)); findings += 1
        if not fm.get("name"):
            print("%s: %s/SKILL.md missing `name:`" % (PREFIX, name)); findings += 1
        elif fm["name"] != name:
            print("%s: %s/SKILL.md name mismatch (%s)" % (PREFIX, name, fm["name"])); findings += 1
        desc = fm.get("description", "")
        if not desc:
            print("%s: %s/SKILL.md missing `description:`" % (PREFIX, name)); findings += 1
        elif len(desc) > MAX_DESC:
            print("%s: %s/SKILL.md description %d > %d chars" % (PREFIX, name, len(desc), MAX_DESC)); findings += 1
        if len(text.splitlines()) > MAX_LINES:
            print("%s: %s/SKILL.md is %d lines > %d" % (PREFIX, name, len(text.splitlines()), MAX_LINES)); findings += 1
        for rel in _AT_REF_RE.findall(text):
            if not os.path.exists(os.path.join(root, name, rel)):
                print("%s: %s/SKILL.md dangling @reference `@%s`" % (PREFIX, name, rel)); findings += 1
        for ref in _slash_skill_refs(text):
            if ref not in names and ref not in _SLASH_ALLOW:
                print("%s: %s/SKILL.md references absent skill command `/%s`"
                      % (PREFIX, name, ref)); findings += 1

    trig = os.path.join(root, "TRIGGERS.md")
    if os.path.exists(trig):
        trig_text = ac.read_text(trig)
        for ref in _slash_skill_refs(trig_text):
            if ref not in names and ref not in _SLASH_ALLOW:
                print("%s: TRIGGERS.md references absent skill command `/%s`"
                      % (PREFIX, ref)); findings += 1
        owners = _triggers_owners(trig_text)
        for owner in owners:
            if owner not in names:
                print("%s: TRIGGERS.md names absent skill `%s`" % (PREFIX, owner)); findings += 1
        for name in names:
            if owners.count(name) == 0:
                print("%s: skill `%s` has no TRIGGERS.md row (unrouted)" % (PREFIX, name)); findings += 1
            elif owners.count(name) > 1:
                print("%s: skill `%s` owns %d rows (one intent per row)" % (PREFIX, name, owners.count(name)))
                findings += 1
    elif names:
        print("%s: skills present but TRIGGERS.md missing" % PREFIX); findings += 1

    if findings == 0:
        print("%s: %d skill(s), 0 finding(s)" % (PREFIX, len(names)))
        return 0
    print("%s: %d finding(s)" % (PREFIX, findings))
    return 1


def main(argv):
    cfg = ac.load_targets()
    cmd = argv[1] if len(argv) > 1 else "check"
    if cmd in ("check", "sync", "status"):
        rc = _check(cfg)
        return 0 if cmd == "status" else rc
    print("usage: skills-links.py check|sync|status")
    return 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))