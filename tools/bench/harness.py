#!/usr/bin/env python3
"""Benchmark harness: placeholder/validation (T0B-4) + synthetic 100/1k/10k baseline (T1B-3)."""
import argparse
import hashlib
import importlib.util
import json
import os
import pathlib
import platform
import re
import shutil
import socket
import statistics
import subprocess
import sys
import tempfile
import time

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
SCHEMA = HERE / "protocol.schema.json"
SCENARIOS = {"targets-100": 100, "targets-1000": 1000, "targets-10000": 10000}
MODES = ("cold", "warm")
BASELINE_FILES = [
    "%s-%s.json" % (scenario, mode)
    for scenario in sorted(SCENARIOS, key=lambda s: SCENARIOS[s])
    for mode in MODES
]
REGRESSION_RATIO = 1.5
CONTEXT_FIELDS = ("hardware", "os", "runner", "toolchain")


def load_validator():
    spec = importlib.util.spec_from_file_location("vs", str(ROOT / "scripts/ci/validate-schemas.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def validate_record(record):
    vs = load_validator()
    schema = json.loads(SCHEMA.read_text(encoding="utf-8"))
    errs = vs.validate(record, schema)
    if isinstance(record, dict) and "measurements" in record:
        if record.get("repeats") != len(record.get("measurements", [])):
            errs.append("repeats (%r) must equal len(measurements) (%d)" % (
                record.get("repeats"), len(record.get("measurements", []))))
        if record.get("placeholderRecord") is True:
            for m in record.get("measurements", []):
                if m.get("graphMs") != 0 or m.get("planMs") != 0 or m.get("peakMemoryBytes") != 0:
                    errs.append("placeholderRecord measurements must be zero")
                    break
    return errs


def placeholder_record():
    return {
        "schemaVersion": 1,
        "placeholderRecord": True,
        "scenario": "targets-100",
        "mode": "cold",
        "repeats": 5,
        "measurements": [
            {"graphMs": 0, "planMs": 0, "peakMemoryBytes": 0} for _ in range(5)
        ],
        "statistics": {"medianMs": 0, "minMs": 0, "maxMs": 0, "medianPeakMemoryBytes": 0},
        "context": {
            "commit": "placeholder",
            "polyorchVersion": "0.1.0",
            "hardware": {"cpuModel": "placeholder", "logicalCpus": 1, "memoryBytes": 0},
            "os": {"name": "linux", "version": "placeholder", "arch": "x86_64", "kernel": "placeholder"},
            "runner": {"kind": "local", "label": "placeholder", "image": "placeholder"},
            "toolchain": {"rust": "1.100.1", "quickjs": "2026-06-04"},
        },
    }


def _read_key_value(path):
    out = {}
    try:
        for line in pathlib.Path(path).read_text(encoding="utf-8", errors="ignore").splitlines():
            if "=" in line:
                k, v = line.split("=", 1)
                out[k.strip()] = v.strip().strip('"')
    except OSError:
        pass
    return out


def hardware_context():
    cpu = "unknown"
    try:
        for line in pathlib.Path("/proc/cpuinfo").read_text(encoding="utf-8", errors="ignore").splitlines():
            if line.lower().startswith("model name"):
                cpu = line.split(":", 1)[1].strip()
                break
    except OSError:
        pass
    mem = 0
    try:
        for line in pathlib.Path("/proc/meminfo").read_text(encoding="utf-8", errors="ignore").splitlines():
            if line.startswith("MemTotal:"):
                mem = int(line.split()[1]) * 1024
                break
    except (OSError, ValueError, IndexError):
        pass
    osr = _read_key_value("/etc/os-release")
    return {
        "hardware": {"cpuModel": cpu, "logicalCpus": os.cpu_count() or 1, "memoryBytes": mem},
        "os": {
            "name": "linux" if sys.platform.startswith("linux") else sys.platform,
            "version": osr.get("VERSION_ID") or osr.get("PRETTY_NAME") or "unknown",
            "arch": platform.machine(),
            "kernel": platform.release(),
        },
    }


def toolchain_context(binary):
    pins = json.loads((ROOT / "scripts/ci/pins.json").read_text(encoding="utf-8"))
    return {"rust": pins["rust_toolchain"], "quickjs": pins["quickjs"]["version"]}


def git_commit():
    try:
        r = subprocess.run(["git", "-C", str(ROOT), "rev-parse", "--short", "HEAD"],
                           capture_output=True, text=True, check=False)
        if r.returncode == 0 and r.stdout.strip():
            return r.stdout.strip()
    except OSError:
        pass
    return "unknown"


def generate_workspace(dir_path, n):
    ws = pathlib.Path(dir_path)
    ws.mkdir(parents=True, exist_ok=True)
    (ws / "process.toml").write_text('[build]\ncommand = ["true"]\n', encoding="utf-8")
    lines = [
        "[workspace]",
        'name = "bench"',
        "schema = 1",
        'polyorch = ">=0.1,<0.2"',
        "",
        "[defaults]",
        'env = "dev"',
        'exec = "host"',
        "",
        "[env.dev]",
        'provider = "system"',
        "",
        "[exec.host]",
        'provider = "host"',
        "",
    ]
    for i in range(n):
        tid = "t%06d" % i
        lines.append("[targets.%s]" % tid)
        lines.append('adapter = "process"')
        lines.append('manifest = "process.toml"')
        if i > 0:
            lines.append('needs = ["target:t%06d"]' % (i - 1))
        lines.append("")
    (ws / "polyorch.toml").write_text("\n".join(lines), encoding="utf-8")
    return ws


def _run_measured(cmd, cwd, timeout):
    start = time.perf_counter()
    with tempfile.TemporaryFile() as out_f, tempfile.TemporaryFile() as err_f:
        proc = subprocess.Popen(cmd, cwd=str(cwd), stdout=out_f, stderr=err_f, start_new_session=True)
        pid = 0
        status = 0
        usage = None
        while True:
            try:
                pid, status, usage = os.wait4(proc.pid, os.WNOHANG)
            except ChildProcessError:
                raise RuntimeError("child disappeared while measuring: %s" % " ".join(cmd))
            if pid:
                break
            if (time.perf_counter() - start) > timeout:
                try:
                    os.killpg(proc.pid, 9)
                except OSError:
                    proc.kill()
                try:
                    os.wait4(proc.pid, 0)
                except ChildProcessError:
                    pass
                raise RuntimeError("command timed out (> %d s): %s" % (timeout, " ".join(cmd)))
            time.sleep(0.002)
        elapsed = (time.perf_counter() - start) * 1000.0
        out_f.seek(0); err_f.seek(0)
        out = out_f.read().decode("utf-8", errors="replace")
        err = err_f.read().decode("utf-8", errors="replace")
    code = os.WEXITSTATUS(status) if os.WIFEXITED(status) else (128 + os.WTERMSIG(status))
    if code != 0:
        raise RuntimeError("command failed (%d): %s\n%s" % (code, " ".join(cmd), err[:400]))
    peak_bytes = int(usage.ru_maxrss) * 1024
    return elapsed, peak_bytes, out


def run_scenario(binary, workdir, scenario, mode, repeats, timeout,
                 runner_kind="local", runner_label=None, runner_image=None):
    binary = str(pathlib.Path(binary).resolve())
    if scenario not in SCENARIOS:
        raise ValueError("unknown scenario %s" % scenario)
    if mode not in MODES:
        raise ValueError("unknown mode %s" % mode)
    if repeats < 5:
        raise ValueError("repeats must be >= 5")
    n = SCENARIOS[scenario]
    ws = generate_workspace(workdir, n)
    manifest = str(ws / "polyorch.toml")
    last = "t%06d" % (n - 1)
    if mode == "cold":
        shutil.rmtree(ws / ".polyorch", ignore_errors=True)
    else:
        # One warmup invocation with state intact (graph/plan are read-only).
        _run_measured([binary, "graph", "--json", "--manifest", manifest], ws, timeout)
        _run_measured([binary, "plan", "target:" + last, "--json", "--manifest", manifest], ws, timeout)
    measurements = []
    for i in range(repeats):
        if mode == "cold":
            shutil.rmtree(ws / ".polyorch", ignore_errors=True)
        g_ms, g_rss, g_out = _run_measured(
            [binary, "graph", "--json", "--manifest", manifest], ws, timeout)
        g_json = json.loads(g_out)
        if len(g_json.get("data", {}).get("nodes", [])) < n:
            raise RuntimeError("graph returned fewer than %d nodes" % n)
        p_ms, p_rss, p_out = _run_measured(
            [binary, "plan", "target:" + last, "--json", "--manifest", manifest], ws, timeout)
        p_json = json.loads(p_out)
        if len(p_json.get("data", {}).get("steps", [])) < n:
            raise RuntimeError("plan returned fewer than %d steps" % n)
        measurements.append({
            "graphMs": round(g_ms, 3),
            "planMs": round(p_ms, 3),
            "peakMemoryBytes": max(g_rss, p_rss),
        })
    totals = [m["graphMs"] + m["planMs"] for m in measurements]
    peaks = sorted(m["peakMemoryBytes"] for m in measurements)
    stats = {
        "medianMs": round(statistics.median(totals), 3),
        "minMs": round(min(totals), 3),
        "maxMs": round(max(totals), 3),
        "medianPeakMemoryBytes": int(statistics.median(peaks)),
    }
    ctx_hw = hardware_context()
    version = subprocess.run([binary, "--version"], capture_output=True, text=True, check=True).stdout.strip()
    runner = {
        "kind": runner_kind,
        "label": runner_label or socket.gethostname(),
        "image": runner_image or (ctx_hw["os"]["name"] + " " + ctx_hw["os"]["version"]),
    }
    record = {
        "schemaVersion": 1,
        "placeholderRecord": False,
        "scenario": scenario,
        "mode": mode,
        "repeats": repeats,
        "measurements": measurements,
        "statistics": stats,
        "context": {
            "commit": git_commit(),
            "polyorchVersion": version,
            "hardware": ctx_hw["hardware"],
            "os": ctx_hw["os"],
            "runner": runner,
            "toolchain": toolchain_context(binary),
        },
    }
    errs = validate_record(record)
    if errs:
        raise RuntimeError("generated benchmark record invalid: %s" % errs)
    return record


def sha256_file(path):
    return hashlib.sha256(pathlib.Path(path).read_bytes()).hexdigest()


def write_baseline(out_dir, binary, repeats, timeout, runner_kind, runner_label, runner_image):
    out = pathlib.Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="polyorch-bench-ws-") as tmp:
        for scenario in sorted(SCENARIOS, key=lambda s: SCENARIOS[s]):
            for mode in MODES:
                rec = run_scenario(binary, pathlib.Path(tmp) / ("%s-%s" % (scenario, mode)),
                                   scenario, mode, repeats, timeout,
                                   runner_kind, runner_label, runner_image)
                name = "%s-%s.json" % (scenario, mode)
                (out / name).write_text(json.dumps(rec, indent=2, sort_keys=True) + "\n", encoding="utf-8")
                print("benchmark: wrote %s/%s (median %.2f ms, peak %d bytes)" % (
                    out_dir, name, rec["statistics"]["medianMs"], rec["statistics"]["medianPeakMemoryBytes"]))
    sums = []
    for name in sorted(BASELINE_FILES):
        sums.append("%s  %s" % (sha256_file(out / name), name))
    (out / "SHA256SUMS").write_text("\n".join(sums) + "\n", encoding="utf-8")
    (out / "README.md").write_text(
        "# Benchmark Baseline\n\n"
        "Generated by `python3 tools/bench/harness.py --write-baseline benchmarks/baseline --binary target/release/polyorch --repeats 5`.\n\n"
        "Records: 100/1k/10k synthetic chain targets, cold (fresh process after removing\n"
        "transient `.polyorch/`) and warm (after one warmup invocation with state intact),\n"
        ">=5 repeats, median/min/max total graph+plan ms, median peak RSS (including child\n"
        "processes via wait4), hardware/OS/runner/toolchain context. Artifacts are\n"
        "checksummed in `SHA256SUMS`; `--verify-baseline benchmarks/baseline` validates\n"
        "schema, checksums, and record invariants.\n\n"
        "Re-baseline invalidation rule: re-run and update these artifacts whenever the\n"
        "runner/hardware, OS/image, toolchain, harness measurement code, or synthetic\n"
        "scenario changes. The recorded `commit` identifies the measured source; a new\n"
        "commit is compared against this baseline and does not by itself require a refresh.\n"
        "T3-9 ruling: same-context median time or peak-memory regression over 1.5x fails;\n"
        "context mismatch is advisory only (see docs/plans/next-gen-orchestrator/BENCHMARK.md).\n",
        encoding="utf-8")
    return 0


def _load_comparable(path):
    rec = json.loads(path.read_text(encoding="utf-8"))
    errs = validate_record(rec)
    if errs:
        raise ValueError("%s: %s" % (path, "; ".join(errs)))
    if rec.get("placeholderRecord") is not False:
        raise ValueError("%s: placeholderRecord must be false" % path)
    if rec.get("repeats", 0) < 5:
        raise ValueError("%s: repeats must be >= 5" % path)
    return rec


def _context_diff(base_ctx, cand_ctx):
    diffs = []
    for field in CONTEXT_FIELDS:
        if base_ctx.get(field) != cand_ctx.get(field):
            diffs.append(field)
    return diffs


def compare_baseline(base_dir, cand_dir):
    """Compare candidate records to baseline: same-context >1.5x fails; mismatch reports."""
    base = pathlib.Path(base_dir)
    cand = pathlib.Path(cand_dir)
    errors = []
    lines = []
    for name in BASELINE_FILES:
        bp = base / name
        cp = cand / name
        if not bp.is_file():
            errors.append("baseline artifact missing: %s" % bp)
            continue
        if not cp.is_file():
            errors.append("candidate artifact missing: %s" % cp)
            continue
        try:
            brec = _load_comparable(bp)
            crec = _load_comparable(cp)
        except (OSError, ValueError) as exc:
            errors.append("comparison input invalid: %s" % exc)
            continue
        expected_scenario, expected_mode = name[:-5].rsplit("-", 1)
        if brec.get("scenario") != expected_scenario or brec.get("mode") != expected_mode:
            errors.append("%s: baseline scenario/mode mismatch" % name)
            continue
        if crec.get("scenario") != expected_scenario or crec.get("mode") != expected_mode:
            errors.append("%s: candidate scenario/mode mismatch" % name)
            continue
        bstats = brec["statistics"]
        cstats = crec["statistics"]
        base_ms = float(bstats["medianMs"])
        cand_ms = float(cstats["medianMs"])
        base_mem = int(bstats["medianPeakMemoryBytes"])
        cand_mem = int(cstats["medianPeakMemoryBytes"])
        time_limit = base_ms * REGRESSION_RATIO
        mem_limit = base_mem * REGRESSION_RATIO
        diffs = _context_diff(brec.get("context", {}), crec.get("context", {}))
        summary = (
            "%s: time %.3f -> %.3f ms (limit %.3f), peak %d -> %d bytes (limit %d)"
            % (name, base_ms, cand_ms, time_limit, base_mem, cand_mem, mem_limit)
        )
        if diffs:
            lines.append(
                "REPORT %s [advisory: context mismatch: %s; no gate]"
                % (summary, ", ".join(diffs))
            )
            continue
        regressions = []
        if cand_ms > time_limit:
            regressions.append("median time %.3f ms > %.3f ms" % (cand_ms, time_limit))
        if cand_mem > mem_limit:
            regressions.append("median peak %d bytes > %d bytes" % (cand_mem, mem_limit))
        if regressions:
            errors.append("%s: %s" % (name, "; ".join(regressions)))
        else:
            lines.append("REPORT %s [ok]" % summary)
    return errors, lines


def verify_baseline(dir_path):
    base = pathlib.Path(dir_path)
    bad = []
    sums_path = base / "SHA256SUMS"
    if not sums_path.is_file():
        return ["%s missing" % sums_path]
    lines = [l for l in sums_path.read_text(encoding="utf-8").splitlines() if l.strip()]
    seen = {}
    for line in lines:
        parts = line.split()
        if len(parts) != 2 or not re.fullmatch(r"[0-9a-f]{64}", parts[0]):
            bad.append("malformed SHA256SUMS line: %r" % line)
            continue
        seen[parts[1]] = parts[0]
    for name in BASELINE_FILES:
        p = base / name
        if not p.is_file():
            bad.append("baseline artifact missing: %s" % name)
            continue
        if name not in seen:
            bad.append("SHA256SUMS missing %s" % name)
        elif sha256_file(p) != seen[name]:
            bad.append("SHA256SUMS mismatch for %s" % name)
        try:
            rec = json.loads(p.read_text(encoding="utf-8"))
        except ValueError as exc:
            bad.append("%s invalid JSON: %s" % (name, exc))
            continue
        errs = validate_record(rec)
        bad.extend("%s: %s" % (name, e) for e in errs)
        if rec.get("placeholderRecord") is not False:
            bad.append("%s: placeholderRecord must be false" % name)
        if rec.get("scenario") != name.rsplit("-", 1)[0]:
            bad.append("%s: scenario mismatch" % name)
        if rec.get("mode") != name[:-5].rsplit("-", 1)[1]:
            bad.append("%s: mode mismatch" % name)
        if rec.get("repeats", 0) < 5:
            bad.append("%s: repeats must be >= 5" % name)
    extra = sorted(set(seen) - set(BASELINE_FILES))
    for name in extra:
        bad.append("SHA256SUMS has unexpected entry %s" % name)
    return bad


def self_test():
    good = placeholder_record()
    if validate_record(good):
        print("harness self-test FAIL: placeholder record rejected: %s" % validate_record(good))
        return 1
    bad = dict(good)
    bad.pop("context")
    if not validate_record(bad):
        print("harness self-test FAIL: missing-context record accepted")
        return 1
    with tempfile.TemporaryDirectory(prefix="polyorch-bench-") as tmp:
        t = pathlib.Path(tmp)
        p = t / "r.json"
        p.write_text(json.dumps(good), encoding="utf-8")
        if validate_record(json.loads(p.read_text(encoding="utf-8"))):
            print("harness self-test FAIL: round-trip record rejected")
            return 1
        ws = generate_workspace(t / "ws", 7)
        cfg = (ws / "polyorch.toml").read_text(encoding="utf-8")
        if cfg.count("[targets.") != 7 or 'needs = ["target:t000005"]' not in cfg:
            print("harness self-test FAIL: synthetic workspace generation incorrect")
            return 1
        rec = dict(placeholder_record())
        rec["placeholderRecord"] = False
        rec["measurements"] = [dict(m, graphMs=1, planMs=2) for m in rec["measurements"]]
        rec["statistics"] = {"medianMs": 3, "minMs": 3, "maxMs": 3, "medianPeakMemoryBytes": 1000}
        if validate_record(rec):
            print("harness self-test FAIL: valid non-placeholder record rejected: %s" % validate_record(rec))
            return 1
        rec["repeats"] = 6
        if not validate_record(rec):
            print("harness self-test FAIL: repeats mismatch not caught")
            return 1
        # baseline verify red/green in temp dir
        bdir = t / "baseline"
        bdir.mkdir()
        for name in BASELINE_FILES:
            scenario, mode = name[:-5].rsplit("-", 1)
            r = json.loads(json.dumps(rec))
            r["repeats"] = 5
            r["scenario"] = scenario
            r["mode"] = mode
            r["measurements"] = r["measurements"][:5]
            (bdir / name).write_text(json.dumps(r), encoding="utf-8")
        (bdir / "SHA256SUMS").write_text(
            "".join("%s  %s\n" % (sha256_file(bdir / n), n) for n in BASELINE_FILES), encoding="utf-8")
        if verify_baseline(bdir):
            print("harness self-test FAIL: valid baseline rejected: %s" % verify_baseline(bdir)[:2])
            return 1
        cdir = t / "candidate"
        cdir.mkdir()
        for name in BASELINE_FILES:
            shutil.copy(bdir / name, cdir / name)
        errs, lines = compare_baseline(bdir, cdir)
        if errs or len(lines) != len(BASELINE_FILES):
            print("harness self-test FAIL: matching candidate rejected: %s" % (errs[:2],))
            return 1
        target = cdir / BASELINE_FILES[0]
        saved = target.read_text(encoding="utf-8")
        rec0 = json.loads(saved)
        rec0["statistics"]["medianMs"] = float(rec0["statistics"]["medianMs"]) * 1.5 + 0.001
        target.write_text(json.dumps(rec0), encoding="utf-8")
        errs, _ = compare_baseline(bdir, cdir)
        if not any("median time" in e for e in errs):
            print("harness self-test FAIL: >1.5x time regression accepted")
            return 1
        target.write_text(saved, encoding="utf-8")
        rec0 = json.loads(saved)
        rec0["statistics"]["medianPeakMemoryBytes"] = (
            int(rec0["statistics"]["medianPeakMemoryBytes"] * 1.5) + 1
        )
        target.write_text(json.dumps(rec0), encoding="utf-8")
        errs, _ = compare_baseline(bdir, cdir)
        if not any("median peak" in e for e in errs):
            print("harness self-test FAIL: >1.5x memory regression accepted")
            return 1
        target.write_text(saved, encoding="utf-8")
        rec0 = json.loads(saved)
        rec0["context"]["runner"]["label"] = "other-runner"
        target.write_text(json.dumps(rec0), encoding="utf-8")
        errs, lines = compare_baseline(bdir, cdir)
        if errs or not any("context mismatch" in line for line in lines):
            print("harness self-test FAIL: context mismatch did not stay advisory")
            return 1
        target.unlink()
        errs, _ = compare_baseline(bdir, cdir)
        if not any("candidate artifact missing" in e for e in errs):
            print("harness self-test FAIL: missing candidate accepted")
            return 1
        (bdir / BASELINE_FILES[0]).write_text("{}", encoding="utf-8")
        if not verify_baseline(bdir):
            print("harness self-test FAIL: tampered/malformed baseline accepted")
            return 1
    print("harness self-test ok: placeholder/synthetic/repeats/baseline/regression/context red, valid green")
    return 0


def main(argv):
    if "--self-test" in argv:
        return self_test()
    if "--placeholder" in argv:
        rec = placeholder_record()
        errs = validate_record(rec)
        if errs:
            print("harness: placeholder invalid: %s" % errs, file=sys.stderr)
            return 1
        print(json.dumps(rec, sort_keys=True))
        return 0
    if "--validate" in argv:
        i = argv.index("--validate")
        if i + 1 >= len(argv):
            print("usage: harness.py --validate <artifact.json>", file=sys.stderr)
            return 2
        try:
            data = json.loads(pathlib.Path(argv[i + 1]).read_text(encoding="utf-8"))
        except (OSError, ValueError) as exc:
            print("harness: cannot read artifact: %s" % exc, file=sys.stderr)
            return 1
        errs = validate_record(data)
        if errs:
            print("\n".join(errs), file=sys.stderr)
            return 1
        print("harness: valid benchmark artifact")
        return 0
    ap = argparse.ArgumentParser(add_help=False)
    ap.add_argument("--binary", default=str(ROOT / "target/release/polyorch"))
    ap.add_argument("--workdir", default=None)
    ap.add_argument("--scenario", choices=sorted(SCENARIOS), default="targets-100")
    ap.add_argument("--mode", choices=MODES, default="cold")
    ap.add_argument("--repeats", type=int, default=5)
    ap.add_argument("--timeout", type=int, default=120)
    ap.add_argument("--out")
    ap.add_argument("--write-baseline")
    ap.add_argument("--verify-baseline")
    ap.add_argument("--compare-baseline")
    ap.add_argument("--candidate")
    ap.add_argument("--runner-kind", choices=["local", "ci"], default="local")
    ap.add_argument("--runner-label")
    ap.add_argument("--runner-image")
    try:
        args = ap.parse_args(argv)
    except SystemExit:
        print("usage: harness.py [--self-test | --placeholder | --validate FILE | "
              "--scenario S --mode M --repeats N --binary B --out FILE | "
              "--write-baseline DIR | --verify-baseline DIR | "
              "--compare-baseline DIR --candidate DIR]", file=sys.stderr)
        return 2
    if args.verify_baseline:
        bad = verify_baseline(args.verify_baseline)
        if bad:
            print("harness: baseline invalid:\n  " + "\n  ".join(bad), file=sys.stderr)
            return 1
        print("harness: baseline valid (schema, checksums, invariants)")
        return 0
    if args.compare_baseline:
        if not args.candidate:
            print("harness: --compare-baseline requires --candidate DIR", file=sys.stderr)
            return 2
        try:
            errs, lines = compare_baseline(args.compare_baseline, args.candidate)
        except (OSError, ValueError) as exc:
            print("harness: comparison failed: %s" % exc, file=sys.stderr)
            return 1
        for line in lines:
            print(line)
        if errs:
            print("harness: benchmark comparison failed:\n  " + "\n  ".join(errs), file=sys.stderr)
            return 1
        print("harness: benchmark comparison passed (threshold x1.5; mismatched contexts advisory)")
        return 0
    if args.write_baseline:
        if not pathlib.Path(args.binary).is_file():
            print("harness: binary missing: %s (build with cargo build --release --locked --bin polyorch)" % args.binary,
                  file=sys.stderr)
            return 1
        try:
            return write_baseline(args.write_baseline, args.binary, args.repeats, args.timeout,
                                  args.runner_kind, args.runner_label, args.runner_image)
        except (RuntimeError, ValueError, OSError) as exc:
            print("harness: baseline failed: %s" % exc, file=sys.stderr)
            return 1
    if args.out:
        if not pathlib.Path(args.binary).is_file():
            print("harness: binary missing: %s" % args.binary, file=sys.stderr)
            return 1
        try:
            with tempfile.TemporaryDirectory(prefix="polyorch-bench-ws-") as tmp:
                rec = run_scenario(args.binary, pathlib.Path(args.workdir or tmp) / args.scenario,
                                   args.scenario, args.mode, args.repeats, args.timeout,
                                   args.runner_kind, args.runner_label, args.runner_image)
            pathlib.Path(args.out).write_text(json.dumps(rec, indent=2, sort_keys=True) + "\n", encoding="utf-8")
            print("harness: wrote %s" % args.out)
            return 0
        except (RuntimeError, ValueError, OSError) as exc:
            print("harness: run failed: %s" % exc, file=sys.stderr)
            return 1
    print("usage: harness.py [--self-test | --placeholder | --validate FILE | "
          "--scenario S --mode M --repeats N --binary B --out FILE | "
          "--write-baseline DIR | --verify-baseline DIR | "
          "--compare-baseline DIR --candidate DIR]", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
