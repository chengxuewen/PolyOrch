#!/usr/bin/env python3
"""Validate fenced TOML config examples in docs against the draft config schema and
flag documented contradiction/phase-conflict patterns (T0A-6)."""
import argparse
import json
import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
SKIP_DIRS = {"reference", "plans", "governance"}


# ---- minimal TOML subset parser for fenced examples (tables, arrays, inline tables) ----
def strip_comment(line):
    out = []
    in_str = False
    esc = False
    for ch in line:
        if in_str:
            out.append(ch)
            if esc:
                esc = False
            elif ch == "\\":
                esc = True
            elif ch == '"':
                in_str = False
        else:
            if ch == "#":
                break
            if ch == '"':
                in_str = True
            out.append(ch)
    return "".join(out).strip()


def split_top(text, sep=","):
    parts, cur = [], []
    in_str = False
    esc = False
    depth = 0
    for ch in text:
        if in_str:
            cur.append(ch)
            if esc:
                esc = False
            elif ch == "\\":
                esc = True
            elif ch == '"':
                in_str = False
            continue
        if ch == '"':
            in_str = True
            cur.append(ch)
        elif ch in "[{":
            depth += 1
            cur.append(ch)
        elif ch in "]}":
            depth -= 1
            cur.append(ch)
        elif ch == sep and depth == 0:
            parts.append("".join(cur).strip())
            cur = []
        else:
            cur.append(ch)
    if "".join(cur).strip():
        parts.append("".join(cur).strip())
    return parts


def parse_value(text):
    text = text.strip()
    if text.startswith('"') and text.endswith('"'):
        return json.loads(text)
    if text == "true":
        return True
    if text == "false":
        return False
    if re.fullmatch(r"-?[0-9]+", text):
        return int(text)
    if text.startswith("[") and text.endswith("]"):
        inner = text[1:-1].strip()
        return [parse_value(x) for x in split_top(inner)] if inner else []
    if text.startswith("{") and text.endswith("}"):
        inner = text[1:-1].strip()
        obj = {}
        for item in split_top(inner) if inner else []:
            if "=" not in item:
                raise ValueError("bad inline table item: %r" % item)
            k, v = item.split("=", 1)
            obj[k.strip()] = parse_value(v)
        return obj
    raise ValueError("unsupported TOML value: %r" % text)


def parse_toml(text):
    root = {}
    cur = root
    for lineno, raw in enumerate(text.splitlines(), 1):
        line = strip_comment(raw)
        if not line:
            continue
        if line.startswith("[[") and line.endswith("]]"):
            parts = [x.strip() for x in line[2:-2].split(".")]
            cur = root
            for part in parts[:-1]:
                cur = cur.setdefault(part, {})
                if not isinstance(cur, dict):
                    raise ValueError("line %d: table conflicts with value" % lineno)
            arr = cur.setdefault(parts[-1], [])
            if not isinstance(arr, list):
                raise ValueError("line %d: array-of-tables conflicts with value" % lineno)
            entry = {}
            arr.append(entry)
            cur = entry
            continue
        if line.startswith("[") and line.endswith("]"):
            cur = root
            for part in line[1:-1].split("."):
                cur = cur.setdefault(part.strip(), {})
                if not isinstance(cur, dict):
                    raise ValueError("line %d: table conflicts with value" % lineno)
            continue
        if "=" not in line:
            raise ValueError("line %d: expected key = value" % lineno)
        k, v = line.split("=", 1)
        key = k.strip()
        if key in cur:
            raise ValueError("line %d: duplicate key %s" % (lineno, key))
        cur[key] = parse_value(v)
    return root


def toml_blocks(path):
    text = path.read_text(encoding="utf-8", errors="ignore")
    return re.findall(r"```toml\n(.*?)```", text, re.S)


CONTRADICTIONS = [
    (r'from\s*=\s*\["web/dist/"\]', "tutorial still uses web/dist path"),
    (r"polyorch\.task\.context\(\)", "tutorial uses invalid polyorch.task.context()"),
    (r"polyorch\.log\.info", "tutorial uses invalid polyorch.log.info"),
    (r"before IDE plugin", "architecture diagram carries stale client ordering"),
    (r"optional Xrepo", "Xrepo phase conflict (Phase 2b on-demand only)"),
    (r"first demanded channel", "channel phase conflict (Phase 2b on-demand only)"),
    (r"TUI thin prototype", "TUI phase wording conflict (Phase 2b thin client)"),
    (r"MCP\[\"Phase 2a-2: MCP server \(before IDE plugin\)", "stale client ordering"),
    (r"deprecated alias of `explain`", "why/explain decision is ambiguous"),
    (r"implementation has not started", "stale implementation-not-started wording"),
    (r"old CMake helper surface on this branch", "stale branch wording (old line is separate)"),
]


def scan(root):
    bad = []
    schema_path = root / "schemas/polyorch.schema.json"
    schema = json.loads(schema_path.read_text(encoding="utf-8"))
    sys.path.insert(0, str(root / "scripts/ci"))
    import importlib.util
    spec = importlib.util.spec_from_file_location("vs", str(root / "scripts/ci/validate-schemas.py"))
    vs = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(vs)
    docs = root / "docs"
    for md in sorted(docs.rglob("*.md")):
        rel = md.relative_to(docs)
        in_plans = "plans" in rel.parts
        if md.name == "whitepaper.md" or any(part in SKIP_DIRS for part in rel.parts):
            if not (in_plans and md.name in ("DESIGN.md", "ARCHITECTURE.md")):
                continue
        text = md.read_text(encoding="utf-8", errors="ignore")
        for pat, why in CONTRADICTIONS:
            if in_plans and md.name == "WHITEPAPER.md":
                continue
            if re.search(pat, text):
                bad.append("%s: %s" % (md.relative_to(root), why))
        if md.name in ("tutorials.md", "cli.md") and "polyorch.fs" in text:
            if "not shipped" not in text and "Phase 1a" not in text and "Target Contract" not in text:
                bad.append("%s: JS host example needs an explicit future-phase marker" % md.relative_to(root))
            if "// tools/gen_bindings.js" in text and "not yet shipped" not in text and "not shipped" not in text:
                bad.append("%s: JS example lacks explicit not-shipped marker" % md.relative_to(root))
        for i, block in enumerate(toml_blocks(md), 1):
            if "future-phase" in block.splitlines()[0] if block.splitlines() else False:
                continue
            try:
                doc = parse_toml(block)
            except ValueError as exc:
                bad.append("%s toml block %d: %s" % (md.relative_to(root), i, exc))
                continue
            errs = vs.validate(doc, schema)
            for e in errs[:3]:
                bad.append("%s toml block %d: invalid against schema: %s" % (md.relative_to(root), i, e))
    return bad


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-doc-ex-") as tmp:
        t = pathlib.Path(tmp)
        (t / "docs").mkdir()
        (t / "schemas").mkdir()
        (t / "scripts/ci").mkdir(parents=True)
        for name in ("polyorch.schema.json",):
            (t / "schemas" / name).write_text(
                (ROOT / "schemas" / name).read_text(encoding="utf-8"), encoding="utf-8")
        (t / "scripts/ci/validate-schemas.py").write_text(
            (ROOT / "scripts/ci/validate-schemas.py").read_text(encoding="utf-8"), encoding="utf-8")
        good = (
            "# Doc\n\n```toml\n[workspace]\nname = \"acme\"\nschema = 1\npolyorch = \">=0.1,<0.2\"\n\n"
            "[tasks.gen]\nkind = \"exec\"\nscript = \"t.js\"\nruntime = \"js\"\n"
            "env_binding = \"dev\"\nlimits = { time = \"60s\", ticks = 10000000 }\n```\n")
        (t / "docs/tutorials.md").write_text(good, encoding="utf-8")
        bad = scan(t)
        if bad:
            print("check-doc-examples self-test FAIL: valid fixture rejected: %s" % bad)
            return 1
        (t / "docs/tutorials.md").write_text(
            good.replace('[tasks.gen]\nkind = "exec"', '[tasks.gen]\nkind = "exec"\nenv = "dev"'),
            encoding="utf-8")
        if not scan(t):
            print("check-doc-examples self-test FAIL: invalid task env binding not caught")
            return 1
        (t / "docs/tutorials.md").write_text(good + "\n`why` is a deprecated alias of `explain`\n", encoding="utf-8")
        if not scan(t):
            print("check-doc-examples self-test FAIL: stale contradiction not caught")
            return 1
        print("check-doc-examples self-test ok: valid green, invalid/contradiction red")
        return 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    bad = scan(ROOT)
    if bad:
        print("check-doc-examples: %d finding(s)" % len(bad))
        for b in bad:
            print("  " + b)
        return 1
    print("check-doc-examples: ok (all doc TOML examples validate; contradictions clean)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
