#!/usr/bin/env python3
"""Generate or check the workspace dependency license manifest (T1B-1)."""
import argparse
import json
import pathlib
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
MANIFEST_REL = pathlib.Path("docs/governance/dependency-license-manifest.json")
ALLOWED_LICENSES = {
    "MIT", "Apache-2.0", "0BSD", "BSD-2-Clause", "BSD-3-Clause", "ISC",
    "Zlib", "Unicode-3.0", "Unlicense", "CC0-1.0", "BSL-1.0",
}
QUICKJS = {
    "name": "QuickJS",
    "version": "2026-06-04",
    "license": "MIT",
    "path": "vendor/quickjs/",
    "notice": "THIRD_PARTY_NOTICES",
}


def license_ok(expr):
    if not expr:
        return False
    tokens = expr.replace("(", " ").replace(")", " ").replace("/", " ").split()
    for tok in tokens:
        if tok in ("OR", "AND", "WITH"):
            continue
        if tok not in ALLOWED_LICENSES:
            return False
    return True


def cargo_metadata(root):
    cargo = shutil.which("cargo")
    if not cargo:
        raise RuntimeError("cargo not found; run generation in a Rust toolchain environment")
    out = subprocess.run(
        [cargo, "metadata", "--locked", "--format-version", "1"],
        cwd=root, capture_output=True, text=True,
    )
    if out.returncode != 0:
        raise RuntimeError("cargo metadata failed: " + out.stderr.strip()[:400])
    return json.loads(out.stdout)


def workspace_names(meta):
    ids = set(meta["workspace_members"])
    return {p["name"] for p in meta["packages"] if p["id"] in ids}


def build(root):
    meta = cargo_metadata(root)
    own = workspace_names(meta)
    third = {}
    for pkg in meta["packages"]:
        if pkg["name"] in own:
            continue
        third[(pkg["name"], pkg["version"])] = {
            "name": pkg["name"],
            "version": pkg["version"],
            "license": pkg.get("license") or "UNKNOWN",
        }
    manifest = {
        "schemaVersion": 1,
        "generatedBy": "scripts/ci/dependency_license_manifest.py --write",
        "licensePolicy": "permissive-only allowlist enforced by scripts/ci/check-licenses.py",
        "thirdParty": [third[k] for k in sorted(third)],
        "vendored": [QUICKJS],
    }
    return manifest


def lock_packages(root):
    cargo_lock = root / "Cargo.lock"
    if not cargo_lock.is_file():
        return None
    import re
    text = cargo_lock.read_text(encoding="utf-8")
    own = set()
    cargo = shutil.which("cargo")
    if cargo:
        try:
            own = workspace_names(cargo_metadata(root))
        except RuntimeError:
            own = set()
    out = set()
    for block in re.split(r"(?m)^\[\[package\]\]\s*$", text)[1:]:
        name_m = re.search(r'(?m)^name\s*=\s*"([^"]+)"', block)
        version_m = re.search(r'(?m)^version\s*=\s*"([^"]+)"', block)
        source_m = re.search(r'(?m)^source\s*=\s*"([^"]+)"', block)
        if not name_m or not version_m or not source_m:
            continue
        if name_m.group(1) in own:
            continue
        out.add((name_m.group(1), version_m.group(1)))
    return out

def check(root):
    bad = []
    path = root / MANIFEST_REL
    if not path.is_file():
        return ["%s missing (run scripts/ci/dependency_license_manifest.py --write)" % MANIFEST_REL]
    try:
        manifest = json.loads(path.read_text(encoding="utf-8"))
    except ValueError as exc:
        return ["%s invalid JSON: %s" % (MANIFEST_REL, exc)]
    if manifest.get("schemaVersion") != 1:
        bad.append("dependency manifest schemaVersion must be 1")
    third = manifest.get("thirdParty")
    if not isinstance(third, list):
        bad.append("dependency manifest thirdParty must be a list")
        third = []
    seen = set()
    for item in third:
        name, version, lic = item.get("name"), item.get("version"), item.get("license")
        if not name or not version:
            bad.append("dependency manifest entry missing name/version")
            continue
        seen.add((name, version))
        if not license_ok(lic):
            bad.append("disallowed/unknown license for %s %s: %s" % (name, version, lic))
    locked = lock_packages(root)
    if locked is not None:
        missing = sorted(locked - seen)
        extra = sorted(seen - locked)
        for name, version in missing:
            bad.append("dependency manifest missing Cargo.lock package %s %s" % (name, version))
        for name, version in extra:
            bad.append("dependency manifest has package not in Cargo.lock: %s %s" % (name, version))
    vendored = manifest.get("vendored")
    if not isinstance(vendored, list) or not any(v.get("name") == "QuickJS" and v.get("license") == "MIT" for v in vendored):
        bad.append("dependency manifest missing vendored QuickJS MIT entry")
    notices = root / "THIRD_PARTY_NOTICES"
    if not notices.is_file():
        bad.append("THIRD_PARTY_NOTICES missing")
    else:
        text = notices.read_text(encoding="utf-8", errors="ignore")
        if "QuickJS" not in text or "MIT" not in text:
            bad.append("THIRD_PARTY_NOTICES missing QuickJS MIT notice")
        if str(MANIFEST_REL) not in text:
            bad.append("THIRD_PARTY_NOTICES does not reference %s" % MANIFEST_REL)
        if "integrity only" not in text.lower():
            bad.append("THIRD_PARTY_NOTICES missing integrity-only checksum wording")
    return bad


def write_manifest(root):
    manifest = build(root)
    path = root / MANIFEST_REL
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    return manifest


def self_test():
    import tempfile
    with tempfile.TemporaryDirectory(prefix="polyorch-dep-lic-") as tmp:
        t = pathlib.Path(tmp)
        (t / "docs/governance").mkdir(parents=True)
        (t / "THIRD_PARTY_NOTICES").write_text(
            "QuickJS MIT\nDependency license manifest: docs/governance/dependency-license-manifest.json\n"
            "SHA-256 is integrity only, not publisher authentication.\n", encoding="utf-8")
        (t / "Cargo.lock").write_text('[[package]]\nname = "libc"\nversion = "0.2.1"\nsource = "registry+x"\n',
                                      encoding="utf-8")
        good = {
            "schemaVersion": 1,
            "thirdParty": [{"name": "libc", "version": "0.2.1", "license": "MIT OR Apache-2.0"}],
            "vendored": [{"name": "QuickJS", "version": "2026-06-04", "license": "MIT"}],
        }
        m = t / MANIFEST_REL
        m.write_text(json.dumps(good), encoding="utf-8")
        if check(t):
            print("dependency-license-manifest self-test FAIL: valid fixture rejected: %s" % check(t))
            return 1
        bad = dict(good, thirdParty=[{"name": "libc", "version": "0.2.1", "license": "GPL-3.0"}])
        m.write_text(json.dumps(bad), encoding="utf-8")
        if not check(t):
            print("dependency-license-manifest self-test FAIL: disallowed license accepted")
            return 1
        m.write_text(json.dumps(dict(good, thirdParty=[])), encoding="utf-8")
        if not check(t):
            print("dependency-license-manifest self-test FAIL: missing lock package accepted")
            return 1
        m.write_text(json.dumps(good), encoding="utf-8")
        (t / "THIRD_PARTY_NOTICES").write_text("QuickJS MIT\n", encoding="utf-8")
        if not check(t):
            print("dependency-license-manifest self-test FAIL: missing manifest reference accepted")
            return 1
        print("dependency-license-manifest self-test ok: unknown/gpl/missing/missing-ref red, valid green")
        return 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--write", action="store_true")
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--root", default=str(ROOT))
    args = ap.parse_args(argv)
    root = pathlib.Path(args.root)
    if args.self_test:
        return self_test()
    if args.write:
        write_manifest(root)
        print("dependency license manifest written: %s" % MANIFEST_REL)
        return 0
    bad = check(root)
    if bad:
        print("dependency-license-manifest: %d finding(s)" % len(bad))
        for b in bad:
            print("  " + b)
        return 1
    print("dependency-license-manifest: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
