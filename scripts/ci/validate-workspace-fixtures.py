#!/usr/bin/env python3
"""T0B-4 workspace fixture, negative config corpus, and benchmark protocol validation."""
import argparse
import importlib.util
import json
import os
import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent


def load_mod(name, path):
    spec = importlib.util.spec_from_file_location(name, str(path))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def bench_semantics(rec):
    bad = []
    if rec.get("repeats") != len(rec.get("measurements", [])):
        bad.append("repeats (%r) must equal len(measurements) (%d)" % (
            rec.get("repeats"), len(rec.get("measurements", []))))
    if rec.get("placeholderRecord") is True:
        for m in rec.get("measurements", []):
            if m.get("graphMs") != 0 or m.get("planMs") != 0 or m.get("peakMemoryBytes") != 0:
                bad.append("placeholderRecord measurements must be zero")
                break
    return bad


def scan(root):
    bad = []
    vs = load_mod("vs", root / "scripts/ci/validate-schemas.py")
    doc = load_mod("cde", root / "scripts/ci/check-doc-examples.py")
    schema = json.loads((root / "schemas/polyorch.schema.json").read_text(encoding="utf-8"))
    ws = root / "tests/fixtures/workspace-min"
    toml = ws / "polyorch.toml"
    if not toml.is_file():
        bad.append("workspace-min/polyorch.toml missing")
    else:
        cfg = None
        try:
            cfg = doc.parse_toml(toml.read_text(encoding="utf-8"))
        except ValueError as exc:
            bad.append("workspace-min/polyorch.toml parse error: %s" % exc)
        if cfg is not None:
            for e in vs.validate(cfg, schema):
                bad.append("workspace-min/polyorch.toml: " + e)
            # referenced files exist + cross-check package/environment names
            for rel in ("native/CMakePresets.json", "native/CMakeLists.txt",
                        "crates/host/Cargo.toml", "crates/host/Cargo.lock",
                        "pixi.toml", "pixi.lock", "tools/gen_bindings.js", "idl/schema.idl"):
                if not (ws / rel).is_file():
                    bad.append("workspace-min missing %s" % rel)
            host_cfg = cfg.get("targets", {}).get("host", {})
            try:
                cargo_toml = doc.parse_toml((ws / "crates/host/Cargo.toml").read_text(encoding="utf-8"))
                if cargo_toml.get("package", {}).get("name") != host_cfg.get("package"):
                    bad.append("workspace-min Cargo package name does not match target selector")
            except (ValueError, OSError) as exc:
                bad.append("workspace-min Cargo.toml parse error: %s" % exc)
            lock_text = (ws / "crates/host/Cargo.lock").read_text(encoding="utf-8", errors="ignore")
            if 'name = "host"' not in lock_text:
                bad.append("workspace-min Cargo.lock missing host package")
            env_dev = cfg.get("env", {}).get("dev", {})
            try:
                pixi_toml = doc.parse_toml((ws / env_dev.get("manifest", "pixi.toml")).read_text(encoding="utf-8"))
                if pixi_toml.get("workspace", {}).get("name") != cfg.get("workspace", {}).get("name"):
                    bad.append("workspace-min pixi workspace name mismatch")
                if "linux-64" not in pixi_toml.get("workspace", {}).get("platforms", []):
                    bad.append("workspace-min pixi manifest missing linux-64 platform")
            except (ValueError, OSError) as exc:
                bad.append("workspace-min pixi.toml parse error: %s" % exc)
            pixi_lock = (ws / env_dev.get("lockfile", "pixi.lock")).read_text(encoding="utf-8", errors="ignore")
            if not pixi_lock.startswith("version: 6") or "environments:" not in pixi_lock:
                bad.append("workspace-min pixi.lock missing version/environments structure")
            # CMake preset binaryDir confinement + outside native source dir
            try:
                presets = json.loads((ws / "native/CMakePresets.json").read_text(encoding="utf-8"))
                if presets.get("version") != 3 or not presets.get("configurePresets"):
                    bad.append("workspace-min CMakePresets.json invalid structure")
                source_dir = (ws / "native").resolve()
                ws_root = ws.resolve()
                for preset in presets.get("configurePresets", []):
                    bd = preset.get("binaryDir", "")
                    if "${sourceDir}" in bd:
                        bd_path = os.path.normpath(bd.replace("${sourceDir}", str(source_dir)))
                    else:
                        bd_path = os.path.normpath(os.path.join(str(source_dir), bd))
                    resolved = pathlib.Path(bd_path).resolve()
                    try:
                        resolved.relative_to(ws_root)
                    except ValueError:
                        bad.append("workspace-min CMakePresets binaryDir escapes workspace: %s" % bd)
                    try:
                        resolved.relative_to(source_dir)
                        bad.append("workspace-min CMakePresets binaryDir inside native source dir: %s" % bd)
                    except ValueError:
                        pass
                    try:
                        rel_bd = resolved.relative_to(ws_root).as_posix()
                        if not rel_bd.startswith(".polyorch/build/"):
                            bad.append("workspace-min CMakePresets binaryDir not under .polyorch/build: %s" % bd)
                    except ValueError:
                        pass
            except ValueError as exc:
                bad.append("workspace-min CMakePresets.json invalid JSON: %s" % exc)
            # copy source input exists
            for task_id, task in cfg.get("tasks", {}).items():
                if task.get("kind") == "copy":
                    srcs = task.get("from", [])
                    if isinstance(srcs, str):
                        srcs = [srcs]
                    for src in srcs:
                        if not (ws / src).exists():
                            bad.append("workspace-min copy source missing: %s" % src)
                if task.get("kind") == "exec" and "script" in task:
                    if not (ws / task["script"]).is_file():
                        bad.append("workspace-min task script missing: %s" % task["script"])
            # JS script static policy check
            js = (ws / "tools/gen_bindings.js").read_text(encoding="utf-8", errors="ignore")
            for forbidden in ("require(", "node_modules", "JS_ReadObject", "child_process", "network"):
                if forbidden in js:
                    bad.append("workspace-min JS script contains forbidden token: %s" % forbidden)
            if not re.search(r"polyorch\.fs\.writeFile\(\s*['\"]generated/", js):
                bad.append("workspace-min JS write must target declared outputs generated/")
    # negative config corpus: expected reverse + exact schema errors
    neg_root = root / "tests/negative/config"
    try:
        expected = json.loads((neg_root / "expected.json").read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        bad.append("negative config expected.json unreadable: %s" % exc)
        expected = {}
    files = {f.name for f in neg_root.glob("*.toml")}
    for extra in sorted(set(expected) - files):
        bad.append("negative config expected.json lists missing fixture %s" % extra)
    for f in sorted(neg_root.glob("*.toml")):
        rel = f.name
        if rel not in expected:
            bad.append("negative config %s missing expectation" % rel)
            continue
        try:
            obj = doc.parse_toml(f.read_text(encoding="utf-8"))
        except ValueError as exc:
            bad.append("negative config %s parse error: %s" % (rel, exc))
            continue
        errs = vs.validate(obj, schema)
        if not errs:
            bad.append("negative config %s unexpectedly validated" % rel)
        elif not any(expected[rel] == e for e in errs):
            bad.append("negative config %s expected %r got %r" % (rel, expected[rel], errs[0]))
    # benchmark protocol schema, fixtures, semantics, harness placeholder
    bench_schema_path = root / "tools/bench/protocol.schema.json"
    if not bench_schema_path.is_file():
        bad.append("tools/bench/protocol.schema.json missing")
    else:
        bs = json.loads(bench_schema_path.read_text(encoding="utf-8"))
        for e in vs.lint_schema(bs, "benchmark.schema.json"):
            bad.append(e)
        vp = root / "tests/fixtures/bench/valid.json"
        if not vp.is_file():
            bad.append("bench valid fixture missing")
        else:
            rec = json.loads(vp.read_text(encoding="utf-8"))
            for e in vs.validate(rec, bs):
                bad.append("bench valid.json: " + e)
            for e in bench_semantics(rec):
                bad.append("bench valid.json: " + e)
        inv = root / "tests/fixtures/bench/invalid"
        ep = inv / "expected.json"
        try:
            bexp = json.loads(ep.read_text(encoding="utf-8")) if ep.is_file() else {}
        except ValueError as exc:
            bad.append("bench invalid expected.json invalid: %s" % exc)
            bexp = {}
        if not inv.is_dir() or not list(inv.glob("*.json")):
            bad.append("benchmark invalid fixtures missing")
        else:
            inv_files = {f.name for f in inv.glob("*.json")}
            for extra in sorted(set(bexp) - inv_files):
                bad.append("bench expected.json lists missing fixture %s" % extra)
            for f in sorted(inv.glob("*.json")):
                if f.name == "expected.json":
                    continue
                if f.name not in bexp:
                    bad.append("bench invalid %s missing expected error" % f.name)
                    continue
                rec = json.loads(f.read_text(encoding="utf-8"))
                errs = vs.validate(rec, bs) + bench_semantics(rec)
                if not errs:
                    bad.append("bench invalid %s unexpectedly validated" % f.name)
                elif not any(bexp[f.name] in e for e in errs):
                    bad.append("bench invalid %s expected %r got %r" % (f.name, bexp[f.name], errs[0]))
        harness = load_mod("bench_harness", root / "tools/bench/harness.py")
        rec = harness.placeholder_record()
        for e in vs.validate(rec, bs) + bench_semantics(rec):
            bad.append("harness placeholder invalid: " + e)
    return bad


def self_test():
    import shutil
    with tempfile.TemporaryDirectory(prefix="polyorch-wsfx-") as tmp:
        t = pathlib.Path(tmp)
        for rel in ("schemas", "tests/fixtures/workspace-min", "tests/negative/config",
                    "tests/fixtures/bench", "tools/bench", "scripts/ci/validate-schemas.py",
                    "scripts/ci/check-doc-examples.py"):
            src = ROOT / rel
            dst = t / rel
            dst.parent.mkdir(parents=True, exist_ok=True)
            if src.is_dir():
                shutil.copytree(src, dst)
            else:
                shutil.copy2(src, dst)
        if scan(t):
            print("validate-workspace-fixtures self-test FAIL: clean copy rejected: %s" % scan(t)[:3])
            return 1
        mutations = []
        def mut_preset():
            p = t / "tests/fixtures/workspace-min/native/CMakePresets.json"
            d = json.loads(p.read_text())
            d["configurePresets"][0]["binaryDir"] = "${sourceDir}/../../escape"
            p.write_text(json.dumps(d))
            orig = json.loads((ROOT / "tests/fixtures/workspace-min/native/CMakePresets.json").read_text())
            return lambda: p.write_text(json.dumps(orig))
        mutations.append(("preset escape", mut_preset))
        def mut_js():
            p = t / "tests/fixtures/workspace-min/tools/gen_bindings.js"
            orig = p.read_text()
            p.write_text(orig + "\nrequire('fs');\n")
            return lambda: p.write_text(orig)
        mutations.append(("js forbidden", mut_js))
        def mut_bench():
            p = t / "tests/fixtures/bench/valid.json"
            orig = p.read_text()
            d = json.loads(orig)
            d["repeats"] = 6
            p.write_text(json.dumps(d))
            return lambda: p.write_text(orig)
        mutations.append(("bench semantics", mut_bench))
        def mut_neg():
            p = t / "tests/negative/config/expected.json"
            orig = p.read_text()
            d = json.loads(orig)
            d["unknown-key.toml"] = "clearly-not-in-error"
            p.write_text(json.dumps(d))
            return lambda: p.write_text(orig)
        mutations.append(("negative expectation", mut_neg))
        def mut_preset_dir():
            p = t / "tests/fixtures/workspace-min/native/CMakePresets.json"
            orig = p.read_text()
            d = json.loads(orig)
            d["configurePresets"][0]["binaryDir"] = "${sourceDir}/../out-build"
            p.write_text(json.dumps(d))
            return lambda: p.write_text(orig)
        mutations.append(("preset not under .polyorch/build", mut_preset_dir))
        def mut_preset_src():
            p = t / "tests/fixtures/workspace-min/native/CMakePresets.json"
            orig = p.read_text()
            d = json.loads(orig)
            d["configurePresets"][0]["binaryDir"] = "${sourceDir}/build"
            p.write_text(json.dumps(d))
            return lambda: p.write_text(orig)
        mutations.append(("preset inside source", mut_preset_src))
        def mut_cargo():
            p = t / "tests/fixtures/workspace-min/crates/host/Cargo.toml"
            orig = p.read_text()
            p.write_text(orig.replace('name = "host"', 'name = "other"', 1))
            return lambda: p.write_text(orig)
        mutations.append(("cargo package mismatch", mut_cargo))
        def mut_pixi():
            p = t / "tests/fixtures/workspace-min/pixi.toml"
            orig = p.read_text()
            p.write_text(orig.replace('platforms = ["linux-64"]', 'platforms = ["osx-64"]'))
            return lambda: p.write_text(orig)
        mutations.append(("pixi platform mismatch", mut_pixi))
        def mut_js_write():
            p = t / "tests/fixtures/workspace-min/tools/gen_bindings.js"
            orig = p.read_text()
            p.write_text(orig.replace('"generated/schema.idl"', '"out/schema.idl"'))
            return lambda: p.write_text(orig)
        mutations.append(("js write outside declared output", mut_js_write))
        for name, fn in mutations:
            restore = fn()
            try:
                if not scan(t):
                    print("validate-workspace-fixtures self-test FAIL: %s not caught" % name)
                    return 1
            finally:
                restore()
        print("validate-workspace-fixtures self-test ok: planted preset/JS/bench/expectation red")
        return 0


def main(argv):
    if "--self-test" in argv:
        return self_test()
    bad = scan(ROOT)
    if bad:
        print("validate-workspace-fixtures: %d finding(s)" % len(bad))
        for b in bad[:40]:
            print("  " + b)
        return 1
    print("validate-workspace-fixtures: ok (workspace-min, negative corpus, benchmark protocol)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
