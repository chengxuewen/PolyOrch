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
    if name == "ci.yml":
        for trig in ("push:", "pull_request:"):
            if trig not in text:
                bad.append("ci.yml: missing trigger %s" % trig)
        for job in ("fast", "msrv", "integration", "security", "system"):
            if not re.search(r"^  %s:\s*$" % job, text, re.M):
                bad.append("ci.yml: missing required job %s" % job)
    if not re.search(r"^permissions:\s*$", text, re.M):
        bad.append("%s: missing top-level permissions:" % name)
    write_lines = re.findall(r"^\s+\S+:\s*write\s*$", text, re.M)
    if "write-all" in text or re.search(r"permissions:\s*\{[^}]*write", text):
        bad.append("%s: workflow grants write permission (least-privilege violation)" % name)
    if write_lines:
        writes = {line.strip() for line in write_lines}
        allowed_writes = {"contents: write", "attestations: write", "id-token: write"}
        allowed = (
            name == "release.yml"
            and "contents: write" in writes
            and writes <= allowed_writes
            and re.search(r"^\s+tags:\s*$", text, re.M) is not None
            and re.search(r"^\s+environment:\s*release\s*$", text, re.M) is not None
            and "check-agentskit-boundary.py --release-gate" in text
            and re.search(r"^\s+attestations:\s*write\s*$", text, re.M) is not None
            and re.search(r"^\s+id-token:\s*write\s*$", text, re.M) is not None
            and re.search(r"uses:\s*actions/attest-build-provenance@[0-9a-f]{40}", text) is not None
        )
        if not allowed:
            bad.append("%s: workflow grants write permission without protected release job gate" % name)
    if re.search(r"^permissions:\s*$", text, re.M) and "contents: read" not in text:
        bad.append("%s: permissions must include contents: read" % name)
    if name == "release.yml":
        for needle in ("check-release-metadata.py", "check-licenses.py", "check-agentskit-boundary.py --release-gate",
                       "build-release.sh", "old-glibc-smoke.sh", "release-smoke.sh", "check-release-credentials.py --release-gate", "release create"):
            if needle not in text:
                bad.append("release.yml missing release gate step/marker: %s" % needle)
        if "pull_request:" in text:
            bad.append("release.yml must not trigger on pull_request")
        if "contents: write" not in text:
            bad.append("release.yml missing scoped contents: write for release publish")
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
        m = re.search(r"\bimage:\s*([^\s#]+)", line)
        if m and not re.fullmatch(r".+@sha256:[0-9a-f]{64}", m.group(1)):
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
    for key in ("rust_toolchain", "msrv", "runners", "rustup_init", "build_image",
                "non_container_pins", "sanitizer"):
        if key not in pins:
            bad.append("pins.json missing %s" % key)
    nc = pins.get("non_container_pins", {})
    for label in pins.get("runners", []):
        if label.startswith("ubuntu-"):
            continue
        entry = nc.get(label)
        if not isinstance(entry, dict):
            bad.append("pins.json non_container_pins missing %s" % label)
            continue
        for field in ("os", "os_version", "toolchain", "source"):
            if not entry.get(field):
                bad.append("pins.json non_container_pins.%s missing %s" % (label, field))
    san = pins.get("sanitizer", {})
    if not san.get("allowed_compiler_versions"):
        bad.append("pins.json sanitizer missing allowed_compiler_versions")
    if not san.get("flags"):
        bad.append("pins.json sanitizer missing flags")
    if not any(k.startswith("macos-") for k in nc):
        bad.append("pins.json missing macOS non-container pin rule")
    if not any(k.startswith("windows-") for k in nc):
        bad.append("pins.json missing Windows non-container pin rule")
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
    nightly = wf_dir / "nightly.yml"
    if nightly.is_file():
        text = nightly.read_text(encoding="utf-8", errors="ignore")
        if not re.search(r"^  parallel-build-real-nightly:\s*$", text, re.M):
            bad.append("nightly.yml: missing parallel-build-real-nightly job")
        if "scripts/ci/test-parallel-real.sh all --require-all" not in text:
            bad.append("nightly.yml: missing parallel real smoke command (all --require-all)")
        if "scripts/ci/parallel-tools/pixi.toml" not in text:
            bad.append("nightly.yml: missing pinned parallel toolchain fixture")
    integration = root / "scripts/ci/lanes/integration.manifest"
    if integration.is_file():
        text = integration.read_text(encoding="utf-8", errors="ignore")
        if "bash scripts/ci/test-parallel-real.sh --self-test" not in text:
            bad.append("integration.manifest: missing test-parallel-real.sh --self-test")
    return bad


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-wf-") as tmp:
        t = pathlib.Path(tmp)
        (t / "scripts/ci").mkdir(parents=True)
        (t / ".github/workflows").mkdir(parents=True)
        pins = {
            "rust_toolchain": "1.100.1",
            "msrv": "1.85",
            "runners": ["ubuntu-24.04", "macos-14", "windows-2022"],
            "rustup_init": {"version": "1.29.4", "sha256": "a" * 64},
            "build_image": {"ref": "debian:bullseye-slim@sha256:" + "b" * 64},
            "non_container_pins": {
                "macos-14": {"os": "macos", "os_version": "14", "toolchain": "rust 1.100.1", "source": "fixture"},
                "windows-2022": {"os": "windows", "os_version": "x", "toolchain": "rust 1.100.1", "source": "fixture"}},
            "sanitizer": {"allowed_compiler_versions": ["cc fixture"], "flags": "-fsanitize=address"},
        }
        (t / "scripts/ci/pins.json").write_text(json.dumps(pins), encoding="utf-8")
        (t / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.100.1"\n', encoding="utf-8")
        (t / "Cargo.toml").write_text('[workspace.package]\nrust-version = "1.85"\n', encoding="utf-8")
        wf = t / ".github/workflows/ci.yml"
        good = (
            "name: CI\non:\n  push:\n  pull_request:\npermissions:\n  contents: read\njobs:\n"
            "  fast:\n    runs-on: ubuntu-24.04\n    steps:\n"
            "      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262\n"
            "  msrv:\n    runs-on: ubuntu-24.04\n    steps: []\n"
            "  integration:\n    runs-on: ubuntu-24.04\n    steps: []\n"
            "  security:\n    runs-on: ubuntu-24.04\n    steps: []\n"
            "  system:\n    runs-on: ubuntu-24.04\n    steps: []\n"
        )
        wf.write_text(good, encoding="utf-8")
        lane_manifest = t / "scripts/ci/lanes/integration.manifest"
        lane_manifest.parent.mkdir(parents=True)
        lane_manifest.write_text("bash scripts/ci/test-parallel-real.sh --self-test\n", encoding="utf-8")
        nightly = t / ".github/workflows/nightly.yml"
        nightly_good = (
            "name: Nightly\non:\n  schedule:\n    - cron: \"0 3 * * *\"\n"
            "permissions:\n  contents: read\njobs:\n"
            "  parallel-build-real-nightly:\n    runs-on: ubuntu-24.04\n    steps:\n"
            "      - run: |\n          pixi install --manifest-path scripts/ci/parallel-tools/pixi.toml --locked\n"
            "          bash scripts/ci/test-parallel-real.sh all --require-all\n"
        )
        nightly.write_text(nightly_good, encoding="utf-8")
        if scan(t):
            print("check-ci-workflows self-test FAIL: valid fixture rejected: %s" % scan(t))
            return 1
        # parallel registration negatives: missing self-test or nightly job must be red.
        lane_manifest.write_text("# missing parallel self-test\n", encoding="utf-8")
        if not scan(t):
            print("check-ci-workflows self-test FAIL: missing parallel self-test accepted")
            return 1
        lane_manifest.write_text("bash scripts/ci/test-parallel-real.sh --self-test\n", encoding="utf-8")
        nightly.write_text(nightly_good.replace("  parallel-build-real-nightly:\n", "  removed-job:\n"), encoding="utf-8")
        if not scan(t):
            print("check-ci-workflows self-test FAIL: missing parallel nightly job accepted")
            return 1
        nightly.write_text(nightly_good, encoding="utf-8")
        cases = [
            good.replace("11d5960a326750d5838078e36cf38b85af677262", "v4"),
            good.replace("permissions:\n  contents: read\n", "permissions: write-all\n"),
            good.replace("permissions:\n  contents: read\n", "permissions: { contents: write }\n"),
            good.replace("ubuntu-24.04", "ubuntu-latest"),
            good.replace("  security:\n", "  security-removed:\n"),
            good + "jobs2:\n  img:\n    runs-on: ubuntu-24.04\n    container:\n      image: debian:latest # sha256:" + "a"*64 + "\n",
            good + "jobs3:\n  img:\n    runs-on: ubuntu-24.04\n    container:\n      image: debian@sha256:short\n",
        ]
        for i, bad_wf in enumerate(cases):
            wf.write_text(bad_wf, encoding="utf-8")
            if not scan(t):
                print("check-ci-workflows self-test FAIL: planted case %d not caught" % i)
                return 1
        wf.write_text(good, encoding="utf-8")
        rel = t / ".github/workflows/release.yml"
        rel_good = (
            "name: Release\non:\n  push:\n    tags:\n      - \"v*\"\n"
            "permissions:\n  contents: read\n"
            "jobs:\n  release:\n    runs-on: ubuntu-24.04\n    environment: release\n"
            "    permissions:\n      contents: write\n      attestations: write\n      id-token: write\n    steps:\n"
            "      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262\n"
            "      - uses: actions/attest-build-provenance@4d101475d8b20a2381f78447822ac1eab6504dd8 # v4.2.2\n"
            "      - run: |\n          python3 scripts/ci/check-release-metadata.py\n"
            "          python3 scripts/ci/check-licenses.py\n"
            "          python3 scripts/ci/check-agentskit-boundary.py --release-gate\n"
            "          bash scripts/release/build-release.sh\n"
            "          bash scripts/ci/old-glibc-smoke.sh\n"
            "          bash scripts/ci/release-smoke.sh\n"
            "          python3 scripts/ci/check-release-credentials.py --release-gate\n"
            "          gh release create\n"
        )
        rel.write_text(rel_good, encoding="utf-8")
        if scan(t):
            print("check-ci-workflows self-test FAIL: valid release fixture rejected: %s" % scan(t))
            return 1
        for rel_bad in (
            rel_good.replace("    environment: release\n", ""),
            rel_good.replace("check-agentskit-boundary.py --release-gate", "true"),
            rel_good.replace("old-glibc-smoke.sh", "true"),
            rel_good.replace("      contents: write\n", ""),
            rel_good.replace("      attestations: write\n", ""),
            rel_good.replace("      id-token: write\n", ""),
            rel_good.replace("actions/attest-build-provenance@4d101475d8b20a2381f78447822ac1eab6504dd8", "actions/attest-build-provenance@v4"),
            rel_good.replace("  push:\n", "  pull_request:\n  push:\n"),
        ):
            rel.write_text(rel_bad, encoding="utf-8")
            if not scan(t):
                print("check-ci-workflows self-test FAIL: invalid release fixture accepted")
                return 1
        rel.write_text(rel_good, encoding="utf-8")
        (t / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "9.9.9"\n', encoding="utf-8")
        if not scan(t):
            print("check-ci-workflows self-test FAIL: pin mismatch not caught")
            return 1
        (t / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.100.1"\n', encoding="utf-8")
        pins_bad = json.loads((t / "scripts/ci/pins.json").read_text())
        del pins_bad["non_container_pins"]["macos-14"]["toolchain"]
        (t / "scripts/ci/pins.json").write_text(json.dumps(pins_bad), encoding="utf-8")
        if not scan(t):
            print("check-ci-workflows self-test FAIL: missing non-container toolchain pin not caught")
            return 1
        print("check-ci-workflows self-test ok: unpinned/write/latest/mismatch/runner-pin red, valid green")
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
