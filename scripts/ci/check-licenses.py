#!/usr/bin/env python3
"""Project license checks: dual license files + workspace license field (T1B-1 adds dependency inventory)."""
import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent


def scan(root):
    bad = []
    for name, needle in (
        ("LICENSE-APACHE", "Apache License"),
        ("LICENSE-MIT", "MIT License"),
        ("LICENSE", "Apache License"),
    ):
        p = root / name
        if not p.is_file():
            bad.append("%s missing" % name)
        elif needle not in p.read_text(encoding="utf-8", errors="ignore"):
            bad.append("%s does not contain expected license text" % name)
    cargo = root / "Cargo.toml"
    if not cargo.is_file():
        bad.append("Cargo.toml missing")
    else:
        text = cargo.read_text(encoding="utf-8")
        if 'license = "MIT OR Apache-2.0"' not in text:
            bad.append("Cargo.toml workspace.package license must be MIT OR Apache-2.0")
    for f in sorted((root / "crates").glob("*/Cargo.toml")) if (root / "crates").is_dir() else []:
        text = f.read_text(encoding="utf-8")
        if "license.workspace = true" not in text:
            bad.append("%s missing license.workspace = true" % f.relative_to(root))
    if (root / "Cargo.lock").is_file():
        import subprocess
        dep = subprocess.run([sys.executable, str(ROOT / "scripts/ci/dependency_license_manifest.py"), "--root", str(root)],
                             capture_output=True, text=True)
        if dep.returncode != 0:
            bad.append("dependency license inventory failed: " + (dep.stdout + dep.stderr).strip())
    return bad


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-license-") as tmp:
        t = pathlib.Path(tmp)
        (t / "LICENSE").write_text("Apache License\n", encoding="utf-8")
        (t / "LICENSE-APACHE").write_text("Apache License\n", encoding="utf-8")
        (t / "LICENSE-MIT").write_text("MIT License\n", encoding="utf-8")
        (t / "Cargo.toml").write_text('[workspace.package]\nlicense = "MIT OR Apache-2.0"\n', encoding="utf-8")
        (t / "crates/x").mkdir(parents=True)
        (t / "crates/x/Cargo.toml").write_text("[package]\nlicense.workspace = true\n", encoding="utf-8")
        if scan(t):
            print("check-licenses self-test FAIL: valid fixture rejected: %s" % scan(t))
            return 1
        (t / "LICENSE-MIT").unlink()
        if not scan(t):
            print("check-licenses self-test FAIL: missing license not caught")
            return 1
        (t / "LICENSE-MIT").write_text("MIT License\n", encoding="utf-8")
        (t / "crates/x/Cargo.toml").write_text("[package]\n", encoding="utf-8")
        if not scan(t):
            print("check-licenses self-test FAIL: missing crate license.workspace not caught")
            return 1
        (t / "crates/x/Cargo.toml").write_text("[package]\nlicense.workspace = true\n", encoding="utf-8")
        (t / "Cargo.toml").write_text('[workspace.package]\nlicense = "MIT"\n', encoding="utf-8")
        if not scan(t):
            print("check-licenses self-test FAIL: wrong workspace license not caught")
            return 1
        import subprocess
        dep = subprocess.run([sys.executable, str(ROOT / "scripts/ci/dependency_license_manifest.py"), "--self-test"],
                             capture_output=True, text=True)
        if dep.returncode != 0:
            print("check-licenses self-test FAIL: dependency license SPDX self-test failed: " + (dep.stdout + dep.stderr).strip())
            return 1
        print("check-licenses self-test ok: missing/wrong metadata/SPDX red, valid green")
        return 0


def main(argv):
    if "--self-test" in argv:
        return self_test()
    bad = scan(ROOT)
    if bad:
        print("check-licenses: %d finding(s)" % len(bad))
        for b in bad:
            print("  " + b)
        return 1
    print("check-licenses: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
