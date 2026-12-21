#!/usr/bin/env python3
"""Verify the vendored QuickJS snapshot: digest, manifest, license/provenance, notices,
no bytecode API usage, no auto-follow-latest path, and historical CVE floor seed."""
import argparse
import hashlib
import json
import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
REQUIRED_FILES = ("LICENSE", "VERSION", "SNAPSHOT.sha256", "PROVENANCE.md",
                  "CVE-RESPONSE.md", "VENDOR-MANIFEST.sha256", "patches/README.md")
VENDOR_EXTRA = (
    "quickjs.c", "quickjs.h", "quickjs-atom.h", "quickjs-opcode.h", "cutils.c",
    "cutils.h", "dtoa.c", "dtoa.h", "libregexp.c", "libregexp.h", "libregexp-opcode.h",
    "libunicode.c", "libunicode.h", "libunicode-table.h", "list.h",
)
CVE_FLOOR_DATE = "2025-04-26"
CVE_FLOOR_SEED = "tests/negative/quickjs-cve-2025-46687-seed.bin"


def walk_files(base):
    out = []
    for p in sorted(base.rglob("*")):
        if p.is_file():
            out.append(p.relative_to(base).as_posix())
    return out


def scan(root):
    bad = []
    pins_path = root / "scripts/ci/pins.json"
    if not pins_path.is_file():
        return ["scripts/ci/pins.json missing"]
    try:
        pins = json.loads(pins_path.read_text(encoding="utf-8"))
    except ValueError as exc:
        return ["pins.json invalid: %s" % exc]
    q = pins.get("quickjs") or {}
    version = q.get("version", "")
    digest = q.get("snapshot_sha256", "")
    if not version or not digest:
        return ["pins.json quickjs version/snapshot_sha256 missing"]
    vendor = root / "vendor/quickjs"
    if not vendor.is_dir():
        return ["vendor/quickjs missing"]
    for rel in REQUIRED_FILES + VENDOR_EXTRA:
        if not (vendor / rel).is_file():
            bad.append("vendor/quickjs/%s missing" % rel)
    if bad:
        return bad
    v = (vendor / "VERSION").read_text(encoding="utf-8").strip()
    if v != version:
        bad.append("vendor VERSION %r != pins quickjs version %r" % (v, version))
    snap = (vendor / "SNAPSHOT.sha256").read_text(encoding="utf-8").split()[0]
    if snap != digest:
        bad.append("SNAPSHOT.sha256 digest != pins quickjs snapshot_sha256")
    manifest_path = vendor / "VENDOR-MANIFEST.sha256"
    listed = {}
    for line in manifest_path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        if "  " not in line:
            bad.append("VENDOR-MANIFEST malformed line: %r" % line)
            continue
        h, rel = line.split("  ", 1)
        listed[rel] = h
        p = vendor / rel
        if not p.is_file():
            bad.append("VENDOR-MANIFEST lists missing file: %s" % rel)
        elif hashlib.sha256(p.read_bytes()).hexdigest() != h:
            bad.append("vendored file drift: %s" % rel)
    actual = {f for f in walk_files(vendor) if f != "VENDOR-MANIFEST.sha256"}
    for rel in sorted(actual - set(listed)):
        bad.append("vendor file not covered by VENDOR-MANIFEST: %s" % rel)
    license_text = (vendor / "LICENSE").read_text(encoding="utf-8", errors="ignore")
    for needle in ("Fabrice Bellard", "Charlie Gordon", "Permission is hereby granted"):
        if needle not in license_text:
            bad.append("vendor LICENSE missing %s" % needle)
    prov = (vendor / "PROVENANCE.md").read_text(encoding="utf-8", errors="ignore")
    if version not in prov or digest not in prov:
        bad.append("PROVENANCE.md does not record pinned version/digest")
    notices = root / "THIRD_PARTY_NOTICES"
    if not notices.is_file():
        bad.append("THIRD_PARTY_NOTICES missing")
    else:
        nt = notices.read_text(encoding="utf-8", errors="ignore")
        for needle in ("QuickJS", version, "Fabrice Bellard", "Charlie Gordon", "MIT"):
            if needle not in nt:
                bad.append("THIRD_PARTY_NOTICES missing %s" % needle)
    # no bytecode API usage / no std/os libc source in our code or vendor build
    forbidden = re.compile(r"JS_ReadObject|JS_WriteObject|JS_EvalFunction|qjsc|quickjs-libc")
    scan_roots = [root / "crates/polyorch-script/src", root / "crates/polyorch-script/csrc",
                  root / "crates/polyorch-script/fuzz"]
    crates_dir = root / "crates/polyorch-script"
    for p in scan_roots:
        if not p.exists():
            continue
        files = [p] if p.is_file() else [f for f in p.rglob("*") if f.is_file()]
        for f in files:
            text = f.read_text(encoding="utf-8", errors="ignore")
            if forbidden.search(text):
                bad.append("bytecode/libc API reference in %s" % f.relative_to(root))
    build_rs = crates_dir / "build.rs"
    if build_rs.is_file():
        text = build_rs.read_text(encoding="utf-8", errors="ignore")
        if forbidden.search(text):
            bad.append("bytecode/libc reference in crates/polyorch-script/build.rs")
    for rel in ("vendor/quickjs/qjsc.c", "vendor/quickjs/quickjs-libc.c",
                "vendor/quickjs/qjs.c"):
        if (root / rel).exists():
            bad.append("forbidden vendor file present: %s" % rel)
    # native build must read vendor VERSION, not hardcode the snapshot string
    build_rs = crates_dir / "build.rs"
    if build_rs.is_file():
        btext = build_rs.read_text(encoding="utf-8", errors="ignore")
        if version in btext:
            bad.append("crates/polyorch-script/build.rs hardcodes QuickJS version")
        if "VERSION" not in btext:
            bad.append("crates/polyorch-script/build.rs does not read vendor/quickjs/VERSION")
    lib_rs = crates_dir / "src/lib.rs"
    if lib_rs.is_file() and version in lib_rs.read_text(encoding="utf-8", errors="ignore"):
        bad.append("crates/polyorch-script/src/lib.rs hardcodes QuickJS version")
    # no auto-follow-latest downloader in scripts (exclude this checker)
    scripts_dir = root / "scripts"
    if scripts_dir.is_dir():
        for f in sorted(list(scripts_dir.rglob("*.sh")) + list(scripts_dir.rglob("*.py"))):
            if f.name == "check-quickjs.py":
                continue
            text = f.read_text(encoding="utf-8", errors="ignore")
            if re.search(r"\b(curl|wget)\b[^\n]*quickjs", text, re.I) or \
               re.search(r"quickjs[^\n]*\b(curl|wget)\b", text, re.I):
                bad.append("auto-download quickjs path in %s" % f.relative_to(root))
            if f.name.startswith("update-quickjs"):
                bad.append("auto-update quickjs script present: %s" % f.relative_to(root))
    # historical CVE floor
    if not re.fullmatch(r"\d{4}-\d{2}-\d{2}", version) or version < CVE_FLOOR_DATE:
        bad.append("QuickJS snapshot %s is before CVE-2025-46687 fix floor %s" % (version, CVE_FLOOR_DATE))
    seed = root / CVE_FLOOR_SEED
    if not seed.is_file() or seed.stat().st_size == 0:
        bad.append("historical CVE floor regression seed missing: %s" % CVE_FLOOR_SEED)
    if not (root / "tests/negative/quickjs-cve-2025-46687.md").is_file():
        bad.append("historical CVE floor regression note missing")
    return bad


def _write_fixture(t):
    (t / "scripts/ci").mkdir(parents=True, exist_ok=True)
    (t / "vendor/quickjs/patches").mkdir(parents=True, exist_ok=True)
    (t / "crates/polyorch-script/src").mkdir(parents=True, exist_ok=True)
    (t / "tests/negative").mkdir(parents=True, exist_ok=True)
    version = "2026-06-04"
    digest = "a" * 64
    pins = {"quickjs": {"version": version, "snapshot_sha256": digest}}
    (t / "scripts/ci/pins.json").write_text(json.dumps(pins), encoding="utf-8")
    (t / "vendor/quickjs/VERSION").write_text(version + "\n", encoding="utf-8")
    (t / "vendor/quickjs/SNAPSHOT.sha256").write_text(digest + "  q.tar.xz\n", encoding="utf-8")
    (t / "vendor/quickjs/LICENSE").write_text(
        "Fabrice Bellard\nCharlie Gordon\nPermission is hereby granted, free of charge\n",
        encoding="utf-8")
    (t / "vendor/quickjs/PROVENANCE.md").write_text(version + " " + digest + "\n", encoding="utf-8")
    (t / "vendor/quickjs/CVE-RESPONSE.md").write_text("drill\n", encoding="utf-8")
    (t / "vendor/quickjs/patches/README.md").write_text("no patches\n", encoding="utf-8")
    for name in VENDOR_EXTRA:
        (t / "vendor/quickjs" / name).write_text("/* fixture */\n", encoding="utf-8")
    (t / "THIRD_PARTY_NOTICES").write_text(
        "QuickJS %s Fabrice Bellard Charlie Gordon MIT\n" % version, encoding="utf-8")
    (t / "crates/polyorch-script/src/lib.rs").write_text("// fixture\n", encoding="utf-8")
    (t / CVE_FLOOR_SEED).write_text("seed", encoding="utf-8")
    (t / "tests/negative/quickjs-cve-2025-46687.md").write_text("note\n", encoding="utf-8")
    manifest = []
    for rel in walk_files(t / "vendor/quickjs"):
        if rel == "VENDOR-MANIFEST.sha256":
            continue
        base = t / "vendor/quickjs"
        manifest.append("%s  %s" % (
            hashlib.sha256((base / rel).read_bytes()).hexdigest(), rel))
    (t / "vendor/quickjs/VENDOR-MANIFEST.sha256").write_text(
        "\n".join(manifest) + "\n", encoding="utf-8")


def self_test():
    def case(name, mutate):
        with tempfile.TemporaryDirectory(prefix="polyorch-qjs-") as tmp:
            t = pathlib.Path(tmp)
            _write_fixture(t)
            mutate(t)
            return name, scan(t)

    clean = case("clean", lambda t: None)
    if clean[1]:
        print("check-quickjs self-test FAIL: clean fixture rejected: %s" % clean[1])
        return 1
    cases = [
        case("version drift", lambda t: (t / "vendor/quickjs/VERSION").write_text("latest\n", encoding="utf-8")),
        case("CVE floor", lambda t: (
            (t / "vendor/quickjs/VERSION").write_text("2024-01-01\n", encoding="utf-8"),
            (t / "scripts/ci/pins.json").write_text(
                (t / "scripts/ci/pins.json").read_text().replace("2026-06-04", "2024-01-01"),
                encoding="utf-8"))),
        case("bytecode use", lambda t: (t / "crates/polyorch-script/src/lib.rs").write_text(
            "JS_ReadObject(x);\n", encoding="utf-8")),
        case("auto-download", lambda t: (t / "scripts/ci/fetch.sh").write_text(
            "curl https://bellard.org/quickjs/x\n", encoding="utf-8")),
        case("notices missing", lambda t: (t / "THIRD_PARTY_NOTICES").unlink()),
        case("manifest drift", lambda t: (t / "vendor/quickjs/VENDOR-MANIFEST.sha256").write_text(
            "deadbeef  VERSION\n", encoding="utf-8")),
    ]
    for name, findings in cases:
        if not findings:
            print("check-quickjs self-test FAIL: %s not caught" % name)
            return 1
    print("check-quickjs self-test ok: all planted violations red, clean green")
    return 0

def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--root", default=str(ROOT))
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    bad = scan(pathlib.Path(args.root))
    if bad:
        print("check-quickjs: %d finding(s)" % len(bad))
        for b in bad:
            print("  " + b)
        return 1
    print("check-quickjs: ok (2026-06-04 manifest/license/notices/no-bytecode/CVE floor; "
          "upstream tarball bytes not present offline - digest pinned from live fetch 2026-12-21)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
