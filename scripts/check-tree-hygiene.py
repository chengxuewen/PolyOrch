#!/usr/bin/env python3
"""Tracked tree hygiene gate: root/tests allowlists and whitespace-free paths.

Prevents accidental scratch artifacts (e.g. root `keyword` or a directory named
`build --package ...`) from surviving in the tracked tree. `--self-test` plants
all three violation classes and asserts red, then a clean path list green.
"""
import argparse, pathlib, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
ROOT_ALLOWED = {
    ".agents", ".gitattributes", ".github", ".gitignore", ".gitmodules", ".mcp.json", ".omo", ".polyorch-version",
    ".opencode", "AGENTS.md", "CONSTRAINTS.md", "Cargo.lock", "Cargo.toml", "examples", "LICENSE",
    "polyorch.toml", "pixi.toml", "pixi.lock", "LICENSE-APACHE", "LICENSE-MIT", "README.md", "README_zh.md", "SKILL.md",
    "THIRD_PARTY_NOTICES", "CONTRIBUTING.md", "SECURITY.md", "benchmarks", "bootstrap.sh",
    "clippy.toml", "crates", "docs", "package-lock.json", "package.json", "polyorch.sh",
    "rust-toolchain.toml", "rustfmt.toml", "schemas", "scripts", "tests", "tools", "vendor",
}
TESTS_ALLOWED = {"contract", "fixtures", "golden", "negative", "quarantine.toml"}


def git_paths(root):
    r = subprocess.run(["git", "ls-files", "-z"], cwd=str(root), capture_output=True)
    if r.returncode != 0:
        raise RuntimeError("git ls-files failed: %s" % r.stderr.decode("utf-8", "ignore").strip())
    return [p for p in r.stdout.decode("utf-8", "ignore").split("\0") if p]


def scan(paths):
    bad = []
    if not paths:
        return ["no tracked files provided"]
    for rel in paths:
        parts = rel.split("/")
        top = parts[0]
        if top not in ROOT_ALLOWED:
            bad.append("root entry not allowlisted: %s" % rel)
        if any(ch.isspace() for ch in rel):
            bad.append("tracked path contains whitespace: %r" % rel)
        if len(parts) >= 2 and top == "tests" and parts[1] not in TESTS_ALLOWED:
            bad.append("tests entry not allowlisted: %s" % rel)
    return sorted(set(bad))


def self_test():
    clean = ["Cargo.toml", ".gitmodules", "tools/AgentsKit", "scripts/check.sh",
             "tests/fixtures/a.txt", "crates/core/src/lib.rs", "examples/README.md",
             "pixi.toml", "pixi.lock"]
    if scan(clean):
        print("check-tree-hygiene self-test FAIL: clean list rejected: %s" % scan(clean))
        return 1
    if not scan(clean + ["keyword"]):
        print("check-tree-hygiene self-test FAIL: root stray not caught")
        return 1
    spaced = clean + ["tests/build --package ex --example E301_switch_camera/a.cmake"]
    if len(scan(spaced)) < 2:
        print("check-tree-hygiene self-test FAIL: spaced tests dir not caught twice: %s" % scan(spaced))
        return 1
    if not scan(clean + ["tests/tmp/a.txt"]):
        print("check-tree-hygiene self-test FAIL: tests allowlist not enforced")
        return 1
    print("check-tree-hygiene self-test ok: stray/spaced/unlisted red, clean green")
    return 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    try:
        bad = scan(git_paths(ROOT))
    except RuntimeError as exc:
        print("check-tree-hygiene: %s" % exc)
        return 1
    if bad:
        print("check-tree-hygiene: %d finding(s)" % len(bad))
        for item in bad[:80]:
            print("  " + item)
        return 1
    print("check-tree-hygiene: ok (root/tests allowlists, whitespace-free tracked paths)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
