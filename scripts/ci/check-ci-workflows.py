#!/usr/bin/env python3
"""Static checks for new-line CI workflows: pinned Actions SHAs, least privilege,
pinned non-floating runner labels, pinned container digests, and pin consistency."""
import argparse
import json
import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent


def check_workflow_text(name, text, pins):
    bad = []
    if not re.search(r"^permissions:\s*$", text, re.M):
        bad.append("%s: missing top-level permissions:" % name)
    if "write-all" in text or re.search(r"^\s+\S+:\s*write\s*$", text, re.M):
        bad.append("%s: workflow grants write permission (least-privilege violation)" % name)
    if re.search(r"^permissions:\s*$", text, re.M) and "contents: read" not in text:
        bad.append("%s: permissions must include contents: read" % name)
    for line in text.splitlines():
        m = re.search(r"\buses:\s*(\S+)", line)
        if m:
            ref = m.group(1)
            if not re.search(r"@[0-9a-f]{40}$", ref):
                bad.append("%s: action not pinned to 40-hex SHA: %s" % (name, ref))
        m = re.search(r"\bruns-on:\s*(\S+)", line)
        if m:
            label = m.group(1)
            if "latest" in label:
                bad.append("%s: floating runner label %s" % (name, label))
            elif label not in pins.get("runners", []):
                bad.append("%s: runner label %s not in pins.json runners" % (name, label))
        m = re.search(r"\bimage:\s*(\S+)", line)
        if m and "sha256" not in line and "@sha256:" not in m.group(1):
            bad.append("%s: container image not digest-pinned: %s" % (name, m.group(1)))
    return bad


def check_pins(root):
    bad = []
    pins_path = root / "scripts/ci/pins.json"
    if not pins_path.is_file():
        return ["scripts/ci/pins.json missing"]
    try:
        pins = json.loads(pins_path.read_text(encoding="utf-8"))
    except ValueError as exc:
        return ["scripts/ci/pins.json invalid JSON: %s" % exc]
    for key in ("rust_toolchain", "msrv", "runners", "rustup_init", "build_image"):
        if key not in pins:
            bad.append("pins.json missing %s" % key)
    rustup = pins.get("rustup_init", {})
    for key in ("version", "sha256"):
        if not rustup.get(key):
            bad.append("pins.json rustup_init missing %s" % key)
    image = pins.get("build_image", {})
    if not re.search(r"@sha256:[0-9a-f]{64}$", image.get("ref", "")):
        bad.append("pins.json build_image.ref must include @sha256:<64 hex>")
    rt = root / "rust-toolchain.toml"
    if rt.is_file():
        m = re.search(r'^channel\s*=\s*"([^"]+)"', rt.read_text(encoding="utf-8"), re.M)
        if not m or m.group(1) != pins.get("rust_toolchain"):
            bad.append("rust-toolchain.toml channel does not match pins.json rust_toolchain")
    cargo = root / "Cargo.toml"
    if cargo.is_file():
        m = re.search(r'^rust-version\s*=\s*"([^"]+)"', cargo.read_text(encoding="utf-8"), re.M)
        if not m or m.group(1) != pins.get("msrv"):
            bad.append("Cargo.toml rust-version does not match pins.json msrv")
    return bad


def scan(root):
    bad = check_pins(root)
    pins_path = root / "scripts/ci/pins.json"
    if pins_path.is_file():
        try:
            pins = json.loads(pins_path.read_text(encoding="utf-8"))
        except ValueError:
            pins = {}
    else:
        pins = {}
    wf_dir = root / ".github/workflows"
    files = sorted(wf_dir.glob("*.yml")) + sorted(wf_dir.glob("*.yaml")) if wf_dir.is_dir() else []
    if not files:
        bad.append(".github/workflows has no workflow files")
    for f in files:
        text = f.read_text(encoding="utf-8", errors="ignore")
        bad.extend(check_workflow_text(f.name, text, pins))
    return bad


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-wf-") as tmp:
        t = pathlib.Path(tmp)
        (t / "scripts/ci").mkdir(parents=True)
        (t / ".github/workflows").mkdir(parents=True)
        pins = {
            "rust_toolchain": "1.100.1",
            "msrv": "1.85",
            "runners": ["ubuntu-24.04"],
            "rustup_init": {"version": "1.29.4", "sha256": "a" * 64},
            "build_image": {"ref": "debian:bullseye-slim@sha256:" + "b" * 64},
        }
        (t / "scripts/ci/pins.json").write_text(json.dumps(pins), encoding="utf-8")
        (t / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.100.1"\n', encoding="utf-8")
        (t / "Cargo.toml").write_text('[workspace.package]\nrust-version = "1.85"\n', encoding="utf-8")
        wf = t / ".github/workflows/ci.yml"
        good = (
            "name: CI\npermissions:\n  contents: read\njobs:\n  fast:\n"
            "    runs-on: ubuntu-24.04\n    steps:\n"
            "      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262\n"
        )
        wf.write_text(good, encoding="utf-8")
        if scan(t):
            print("check-ci-workflows self-test FAIL: valid fixture rejected: %s" % scan(t))
            return 1
        cases = [
            good.replace("11d5960a326750d5838078e36cf38b85af677262", "v4"),
            good.replace("permissions:\n  contents: read\n", "permissions: write-all\n"),
            good.replace("ubuntu-24.04", "ubuntu-latest"),
        ]
        for i, bad_wf in enumerate(cases):
            wf.write_text(bad_wf, encoding="utf-8")
            if not scan(t):
                print("check-ci-workflows self-test FAIL: planted case %d not caught" % i)
                return 1
        wf.write_text(good, encoding="utf-8")
        (t / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "9.9.9"\n', encoding="utf-8")
        if not scan(t):
            print("check-ci-workflows self-test FAIL: pin mismatch not caught")
            return 1
        print("check-ci-workflows self-test ok: unpinned/write/latest/mismatch red, valid green")
        return 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    bad = scan(ROOT)
    if bad:
        print("check-ci-workflows: %d finding(s)" % len(bad))
        for b in bad:
            print("  " + b)
        return 1
    print("check-ci-workflows: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
