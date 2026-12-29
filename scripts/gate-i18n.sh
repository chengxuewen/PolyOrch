#!/usr/bin/env bash
# gate-i18n.sh -- C4 gate: artifacts English; only marked/functional CJK literals allowed.
# Chat is exempt. README_zh.md and the canonical Chinese brand string are allowed.
# `--self-test` plants a violation in a scratch tree and asserts red, marked/quoted green.
set -uo pipefail
source "$(dirname "$0")/lib/gate-protocol.sh"
gate_init
cd "$(dirname "$0")/.." || gate_fail "cannot cd to repo root"

python3 - "$@" <<'PY'
import os, pathlib, re, sys, tempfile

CJK = re.compile(r"[\u3000-\u303f\u3400-\u4dbf\u4e00-\u9fff\uff00-\uffef]")
ALLOWED = "面向多语言 monorepo 的可扩展构建编排器。"  # c1:allow:trigger
SKIP = {".git", "node_modules", ".omo", ".superpowers", "target", ".pixi", "book-to-skill",
        ".codegraph", ".refinfo", ".npm-prefix", "__pycache__", ".polyorch", ".cache", "dist"}
ALLOW_FILES = {"README_zh.md", "package-lock.json"}

def triggers_only(line, path):
    if ".agents/skills/" not in path.as_posix():
        return False
    stripped = re.sub(r'"[^"]*"', '', line)
    return not CJK.search(stripped)

def in_nested_repo(p, rootp):
    try:
        rel = p.relative_to(rootp)
    except ValueError:
        return False
    cur = rootp
    for part in rel.parts[:-1]:
        cur = cur / part
        if (cur / ".git").exists():
            return True
    return False

def scan(root):
    bad = []
    rootp = pathlib.Path(root)
    if not rootp.exists():
        return bad
    for p in rootp.rglob("*"):
        if not p.is_file() or p.name in ALLOW_FILES:
            continue
        if any(part in SKIP for part in p.parts):
            continue
        if in_nested_repo(p, rootp):
            continue
        data = p.read_bytes()
        if b"\x00" in data[:8192]:
            continue  # binary
        for i, line in enumerate(data.decode("utf-8", errors="ignore").splitlines(), 1):
            if not CJK.search(line) or ALLOWED in line:
                continue
            if "c1:allow:trigger" in line or "c1:allow:vocab" in line:
                continue
            if triggers_only(line, p):
                continue
            bad.append(f"{p}:{i}")
    return bad

if "--self-test" in sys.argv:
    with tempfile.TemporaryDirectory() as tmp:
        t = pathlib.Path(tmp)
        (t / "red.md").write_text("# x\n\u8fd9\u662f\u672a\u6807\u8bb0\u7684\u4e2d\u6587\n", encoding="utf-8")
        if not scan(t):
            print("gate-i18n self-test: planted CJK not caught")
            sys.exit(1)
        (t / "red.md").write_text("# x\n\u8fd9\u662f\u6807\u8bb0\u884c <!-- c1:allow:trigger -->\n", encoding="utf-8")
        if scan(t):
            print("gate-i18n self-test: marked line not exempt")
            sys.exit(1)
        noext = t / "extensionless"
        noext.write_text("=== \u6620\u5c04 ===\n", encoding="utf-8")
        if not scan(t):
            print("gate-i18n self-test: extensionless CJK not caught")
            sys.exit(1)
        noext.unlink()
        sk = t / ".agents/skills/demo"
        sk.mkdir(parents=True)
        (sk / "SKILL.md").write_text('---\nname: demo\ndescription: "\u89e6\u53d1\u8bcd"\n---\n', encoding="utf-8")
        if scan(t):
            print("gate-i18n self-test: quoted skill trigger not exempt")
            sys.exit(1)
        (t / "canon.md").write_text(f"x {ALLOWED}\n", encoding="utf-8")
        if scan(t):
            print("gate-i18n self-test: canonical string not exempt")
            sys.exit(1)
        sub = t / "tools/dep"
        sub.mkdir(parents=True)
        (sub / ".git").write_text("gitdir: ../.git/modules/dep\n", encoding="utf-8")
        (sub / "README.zh-CN.md").write_text("\u4e2d\u6587\n", encoding="utf-8")
        if scan(t):
            print("gate-i18n self-test: nested repo content not exempt")
            sys.exit(1)
        local = t / ".polyorch/deps/upstream"
        local.mkdir(parents=True)
        (local / "header.h").write_text("// \u4e2d\u6587\n", encoding="utf-8")
        if scan(t):
            print("gate-i18n self-test: generated .polyorch content not exempt")
            sys.exit(1)
        cache = t / ".cache/agents-kit/tools"
        cache.mkdir(parents=True)
        (cache / "report.py").write_text("# \u4e2d\u6587\n", encoding="utf-8")
        if scan(t):
            print("gate-i18n self-test: generated .cache content not exempt")
            sys.exit(1)
        dist = t / "dist/install/upstream"
        dist.mkdir(parents=True)
        (dist / "header.h").write_text("// \u4e2d\u6587\n", encoding="utf-8")
        if scan(t):
            print("gate-i18n self-test: generated dist content not exempt")
            sys.exit(1)
        (t / "outside.md").write_text("\u5916\u90e8\u4e2d\u6587\n", encoding="utf-8")
        if not scan(t):
            print("gate-i18n self-test: planted CJK outside .polyorch not caught")
            sys.exit(1)
        print("gate-i18n self-test ok: red caught; marker/trigger/canonical/nested-repo/.polyorch green")
        sys.exit(0)

bad = scan(".")
if bad:
    print("\n".join(bad[:50]))
    print("gate-i18n: FAIL -- unmarked CJK above (C4). Mark functional literals or translate.")
    sys.exit(1)
print("gate-i18n: ok")
PY
rc=$?
if [ "$rc" -eq 0 ]; then gate_ok "no unmarked CJK"; else gate_fail "unmarked CJK found (C4)"; fi
