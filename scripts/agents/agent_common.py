#!/usr/bin/env python3
"""Shared helpers for the OpenDIADS agent generator (single source: .agents/)."""

import json
import os

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
TARGETS = os.path.join(ROOT, ".agents", "targets.json")
MCP = os.path.join(ROOT, ".agents", "mcp.json")
CANON = os.path.join(ROOT, ".agents")


def load_targets():
    legacy = os.path.join(ROOT, ".agents", "agents", "targets.json")
    if os.path.exists(legacy):
        raise ValueError("legacy targets path present (delete .agents/agents/targets.json)")
    with open(TARGETS, "r", encoding="utf-8") as fh:
        data = json.load(fh)
    if data.get("schema") != 3 or "targets" in data or "opencode_extra_mcp" in data:
        raise ValueError("expected .agents/targets.json schema 3")
    return data


def load_mcp():
    with open(MCP, "r", encoding="utf-8") as fh:
        data = json.load(fh)
    if data.get("schema") != 2 or "mcpServers" in data:
        raise ValueError("expected .agents/mcp.json schema 2")
    return data


def repo_path(rel):
    return os.path.join(ROOT, rel)


def read_json(path):
    with open(path, "r", encoding="utf-8") as fh:
        return json.load(fh)


def write_json(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as fh:
        json.dump(data, fh, indent=2, ensure_ascii=False)
        fh.write("\n")


def read_text(path):
    with open(path, "r", encoding="utf-8") as fh:
        return fh.read()


def write_text(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as fh:
        fh.write(text)


def guard_canonical(path):
    """Return True if `path` lies inside the canonical .agents/ tree (a write here is a violation)."""
    ap = os.path.abspath(path)
    return ap == CANON or ap.startswith(CANON + os.sep)


def replace_region(text, begin, end, body):
    """Replace the block between `begin` and `end` markers (inclusive) with a body."""
    i = text.find(begin)
    if i < 0:
        return text
    j = text.find(end, i)
    if j < 0:
        return text
    return text[: i + len(begin)] + "\n" + body + "\n" + text[j:]