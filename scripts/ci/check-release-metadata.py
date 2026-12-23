#!/usr/bin/env python3
"""Release metadata / version consistency / archive security checks (T1B-1)."""
import argparse
import hashlib
import json
import os
import pathlib
import re
import subprocess
import sys
import tarfile
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
VERSION_RE = re.compile(r"^[0-9]+\.[0-9]+\.[0-9]+$")
REQUIRED_ARCHIVE = {
    "polyorch", "pixi", "LICENSE", "LICENSE-MIT", "LICENSE-APACHE",
    "THIRD_PARTY_NOTICES", ".polyorch-version", "release-metadata.json",
    "docs/governance/dependency-license-manifest.json",
}


def load_pixi_pin():
    pins = json.loads((ROOT / "scripts/ci/pins.json").read_text(encoding="utf-8"))
    return pins["pixi"]


def read_version_file(path):
    if not path.is_file():
        return None, "%s missing" % path
    raw = path.read_text(encoding="utf-8", errors="ignore")
    value = raw[:-1] if raw.endswith("\n") else raw
    if not VERSION_RE.match(value):
        return None, "%s must contain exactly X.Y.Z, got %r" % (path, raw)
    return value, None


def read_cargo_version(root):
    cargo = root / "Cargo.toml"
    if not cargo.is_file():
        return None, "Cargo.toml missing"
    text = cargo.read_text(encoding="utf-8", errors="ignore")
    m = re.search(r"(?ms)^\[workspace\.package\]\s*(.*?)(?=^\[|\Z)", text)
    if not m:
        return None, "Cargo.toml missing [workspace.package]"
    vm = re.search(r'(?m)^version\s*=\s*"([^"]+)"', m.group(1))
    if not vm:
        return None, "Cargo.toml missing [workspace.package] version"
    return vm.group(1), None


def normalize_tag(tag):
    return tag[1:] if tag.startswith("v") else tag


def git(root, *args):
    return subprocess.run(["git", "-C", str(root), *args], capture_output=True, text=True)


def check_repo_guard(root, version, require_clean, require_tag, tag):
    bad = []
    if require_clean or require_tag:
        if not (root / ".git").exists():
            return ["release requires a git repository (%s)" % root]
    if tag:
        if normalize_tag(tag) != version:
            bad.append("tag %s does not match version %s" % (tag, version))
    if require_tag:
        r = git(root, "describe", "--exact-match", "--tags", "HEAD")
        actual = r.stdout.strip()
        if r.returncode != 0 or not actual:
            bad.append("HEAD is not on an exact release tag")
        elif normalize_tag(actual) != version:
            bad.append("exact tag %s does not match version %s" % (actual, version))
    if require_clean:
        r = git(root, "status", "--porcelain=v2", "-z", "--untracked-files=all", "--ignore-submodules=none")
        if r.returncode != 0:
            bad.append("git status failed: " + r.stderr.strip()[:200])
        elif r.stdout:
            entries = [e for e in r.stdout.split("\0") if e]
            bad.append("release worktree is not clean: %d status entry(ies), first=%r" % (len(entries), entries[0][:120]))
        if os.environ.get("POLYORCH_DEV_SOURCE"):
            bad.append("POLYORCH_DEV_SOURCE dev override is set; release requires clean origin")
        if (root / ".polyorch.local.toml").exists():
            bad.append(".polyorch.local.toml dev override present; release requires clean origin")
    return bad


def check_archive(archive, version):
    bad = []
    try:
        tf = tarfile.open(archive, "r:gz")
    except (OSError, tarfile.TarError) as exc:
        return ["cannot open release archive %s: %s" % (archive, exc)]
    members = {}
    with tf:
        for member in tf.getmembers():
            name = member.name
            if name.startswith("./"):
                name = name[2:]
            if not name or name.startswith("/") or any(p in ("..",) for p in name.split("/")):
                bad.append("archive entry has unsafe path: %r" % member.name)
                continue
            if member.issym() or member.islnk():
                bad.append("archive entry is a link: %r" % member.name)
                continue
            if not (member.isfile() or member.isdir()):
                bad.append("archive entry is a special/unsupported type: %r" % member.name)
                continue
            if member.isdir():
                continue
            members[name] = member
        for required in sorted(REQUIRED_ARCHIVE):
            if required not in members:
                bad.append("release archive missing required member: %s" % required)
        if bad:
            return bad
        f = tf.extractfile(members[".polyorch-version"])
        text = f.read().decode("utf-8", errors="replace").strip() if f else ""
        if text != version:
            bad.append("archive .polyorch-version %r != %s" % (text, version))
        f = tf.extractfile(members["release-metadata.json"])
        try:
            meta = json.loads(f.read().decode("utf-8")) if f else {}
        except ValueError as exc:
            bad.append("archive release-metadata.json invalid: %s" % exc)
            meta = {}
        if meta.get("version") != version:
            bad.append("archive release-metadata.json version %r != %s" % (meta.get("version"), version))
        if "integrity only" not in str(meta.get("checksum", {})).lower():
            bad.append("archive release-metadata.json missing checksum integrity-only wording")
        pin = load_pixi_pin()
        bundled = meta.get("bundledTools")
        if not isinstance(bundled, list) or not bundled:
            bad.append("archive release-metadata.json missing bundledTools")
        else:
            pixi_meta = next((item for item in bundled if isinstance(item, dict) and item.get("name") == "pixi"), None)
            if pixi_meta is None:
                bad.append("archive release-metadata.json bundledTools missing pixi")
            else:
                if pixi_meta.get("version") != pin["version"]:
                    bad.append("archive bundledTools pixi version %r != pinned %s" % (pixi_meta.get("version"), pin["version"]))
                if pixi_meta.get("sha256") != pin["sha256"]:
                    bad.append("archive bundledTools pixi sha256 does not match pinned digest")
        f = tf.extractfile(members["THIRD_PARTY_NOTICES"])
        notices = f.read().decode("utf-8", errors="replace") if f else ""
        if "QuickJS" not in notices or "MIT" not in notices:
            bad.append("archive THIRD_PARTY_NOTICES missing QuickJS MIT notice")
        if "Pixi" not in notices or "BSD-3-Clause" not in notices:
            bad.append("archive THIRD_PARTY_NOTICES missing Pixi BSD-3-Clause notice")
        if "docs/governance/dependency-license-manifest.json" not in notices:
            bad.append("archive THIRD_PARTY_NOTICES missing dependency manifest reference")
        f = tf.extractfile(members["polyorch"])
        if f is None or not f.read(4):
            bad.append("archive polyorch binary is empty")
        pixi_member = members["pixi"]
        if pixi_member.mode & 0o111 == 0:
            bad.append("archive pixi must be executable")
        f = tf.extractfile(pixi_member)
        if f is None or not f.read(4):
            bad.append("archive pixi binary is empty")
    return bad


def check_sha256(archive, checksum_file):
    bad = []
    if not checksum_file.is_file():
        return ["checksum file missing: %s" % checksum_file]
    line = checksum_file.read_text(encoding="utf-8", errors="ignore").strip()
    parts = line.split()
    if len(parts) != 2 or not re.fullmatch(r"[0-9a-f]{64}", parts[0]):
        return ["checksum file must be '<64-hex>  <archive-basename>', got %r" % line[:120]]
    want_hash, want_name = parts
    if want_name != archive.name:
        bad.append("checksum filename %s != archive filename %s" % (want_name, archive.name))
    actual = hashlib.sha256(archive.read_bytes()).hexdigest()
    if actual != want_hash:
        bad.append("checksum mismatch for %s" % archive.name)
    return bad


def scan(root, version=None, tag=None, require_clean=False, require_tag=False,
         archive=None, checksum=None):
    bad = []
    file_version, err = read_version_file(root / ".polyorch-version")
    if err:
        bad.append(err)
    cargo_version, err = read_cargo_version(root)
    if err:
        bad.append(err)
    if version is None and file_version:
        version = file_version
    if version is None:
        return bad or ["cannot determine release version"]
    if not VERSION_RE.match(version):
        bad.append("release version must be X.Y.Z: %r" % version)
    if file_version and file_version != version:
        bad.append(".polyorch-version %s != expected %s" % (file_version, version))
    if cargo_version and cargo_version != version:
        bad.append("Cargo.toml version %s != .polyorch-version %s" % (cargo_version, version))
    if tag and normalize_tag(tag) != version:
        bad.append("tag %s != version %s" % (tag, version))
    bad.extend(check_repo_guard(root, version, require_clean, require_tag, tag))
    if archive:
        bad.extend(check_archive(pathlib.Path(archive), version))
    if checksum:
        if not archive:
            bad.append("--sha256 requires --archive")
        else:
            bad.extend(check_sha256(pathlib.Path(archive), pathlib.Path(checksum)))
    return bad


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-relmeta-") as tmp:
        t = pathlib.Path(tmp)
        (t / ".polyorch-version").write_text("0.1.0\n", encoding="utf-8")
        (t / "Cargo.toml").write_text('[workspace.package]\nversion = "0.1.0"\n', encoding="utf-8")
        if scan(t):
            print("check-release-metadata self-test FAIL: valid fixture rejected: %s" % scan(t))
            return 1
        (t / "Cargo.toml").write_text('[workspace.package]\nversion = "0.2.0"\n', encoding="utf-8")
        if not scan(t):
            print("check-release-metadata self-test FAIL: Cargo mismatch not caught")
            return 1
        (t / "Cargo.toml").write_text('[workspace.package]\nversion = "0.1.0"\n', encoding="utf-8")
        if not scan(t, tag="v0.2.0"):
            print("check-release-metadata self-test FAIL: tag mismatch not caught")
            return 1
        # Build good and malicious archives.
        stage = t / "stage"
        stage.mkdir()
        pin = load_pixi_pin()
        (stage / "polyorch").write_bytes(b"\x7fELF")
        (stage / "pixi").write_bytes(b"\x7fELFpixi")
        os.chmod(stage / "pixi", 0o755)
        for name in ("LICENSE", "LICENSE-MIT", "LICENSE-APACHE"):
            (stage / name).write_text("license\n", encoding="utf-8")
        (stage / "THIRD_PARTY_NOTICES").write_text(
            "QuickJS MIT\nPixi BSD-3-Clause\nDependency license manifest: docs/governance/dependency-license-manifest.json\n",
            encoding="utf-8")
        (stage / ".polyorch-version").write_text("0.1.0\n", encoding="utf-8")
        (stage / "release-metadata.json").write_text(
            json.dumps({
                "version": "0.1.0",
                "checksum": "SHA-256 integrity only; not publisher authentication",
                "bundledTools": [{"name": "pixi", "version": pin["version"], "sha256": pin["sha256"]}],
            }), encoding="utf-8")
        (stage / "docs/governance").mkdir(parents=True)
        (stage / "docs/governance/dependency-license-manifest.json").write_text("{}", encoding="utf-8")
        good = t / "polyorch-v0.1.0-x86_64-unknown-linux-gnu.tar.gz"
        with tarfile.open(good, "w:gz") as tf:
            for p in sorted(stage.rglob("*")):
                if p.is_file():
                    tf.add(p, arcname=str(p.relative_to(stage)))
        if check_archive(good, "0.1.0"):
            print("check-release-metadata self-test FAIL: good archive rejected: %s" % check_archive(good, "0.1.0"))
            return 1
        if not check_archive(good, "0.2.0"):
            print("check-release-metadata self-test FAIL: archive version mismatch not caught")
            return 1

        def rebuild_archive(path):
            with tarfile.open(path, "w:gz") as tf:
                for p in sorted(stage.rglob("*")):
                    if p.is_file():
                        tf.add(p, arcname=str(p.relative_to(stage)))

        # Required pixi/tool/notice negatives.
        os.chmod(stage / "pixi", 0o644)
        rebuild_archive(good)
        if not any("executable" in e for e in check_archive(good, "0.1.0")):
            print("check-release-metadata self-test FAIL: non-executable pixi accepted")
            return 1
        os.chmod(stage / "pixi", 0o755)
        pixi_bytes = (stage / "pixi").read_bytes()
        (stage / "pixi").write_bytes(b"")
        rebuild_archive(good)
        if not any("empty" in e for e in check_archive(good, "0.1.0")):
            print("check-release-metadata self-test FAIL: empty pixi accepted")
            return 1
        (stage / "pixi").write_bytes(pixi_bytes)
        os.remove(stage / "pixi")
        rebuild_archive(good)
        if not any("pixi" in e for e in check_archive(good, "0.1.0")):
            print("check-release-metadata self-test FAIL: missing pixi accepted")
            return 1
        (stage / "pixi").write_bytes(pixi_bytes)
        os.chmod(stage / "pixi", 0o755)
        meta_path = stage / "release-metadata.json"
        good_meta = meta_path.read_text(encoding="utf-8")
        meta_obj = json.loads(good_meta)
        meta_obj.pop("bundledTools")
        meta_path.write_text(json.dumps(meta_obj), encoding="utf-8")
        rebuild_archive(good)
        if not any("bundledTools" in e for e in check_archive(good, "0.1.0")):
            print("check-release-metadata self-test FAIL: missing bundledTools accepted")
            return 1
        meta_obj = json.loads(good_meta)
        meta_obj["bundledTools"][0]["sha256"] = "0" * 64
        meta_path.write_text(json.dumps(meta_obj), encoding="utf-8")
        rebuild_archive(good)
        if not any("pixi sha256" in e for e in check_archive(good, "0.1.0")):
            print("check-release-metadata self-test FAIL: wrong bundledTools digest accepted")
            return 1
        meta_path.write_text(good_meta, encoding="utf-8")
        notices_path = stage / "THIRD_PARTY_NOTICES"
        good_notices = notices_path.read_text(encoding="utf-8")
        notices_path.write_text(good_notices.replace("Pixi BSD-3-Clause", "Pixi MIT"), encoding="utf-8")
        rebuild_archive(good)
        if not any("Pixi BSD-3-Clause" in e for e in check_archive(good, "0.1.0")):
            print("check-release-metadata self-test FAIL: missing Pixi BSD-3-Clause notice accepted")
            return 1
        notices_path.write_text(good_notices, encoding="utf-8")
        rebuild_archive(good)
        # checksum file good/mismatch
        h = hashlib.sha256(good.read_bytes()).hexdigest()
        ck = t / (good.name + ".sha256")
        ck.write_text("%s  %s\n" % (h, good.name), encoding="utf-8")
        if check_sha256(good, ck):
            print("check-release-metadata self-test FAIL: good checksum rejected: %s" % check_sha256(good, ck))
            return 1
        ck.write_text("%s  %s\n" % ("0" * 64, good.name), encoding="utf-8")
        if not check_sha256(good, ck):
            print("check-release-metadata self-test FAIL: checksum mismatch not caught")
            return 1
        # malicious archives: symlink, absolute, traversal
        cases = {
            "symlink": (tarfile.SYMTYPE, "evil", "polyorch"),
            "absolute": (tarfile.REGTYPE, "/etc/passwd", None),
            "traversal": (tarfile.REGTYPE, "../escape", None),
        }
        for label, (typ, name, link) in cases.items():
            bad = t / ("bad-%s.tar.gz" % label)
            with tarfile.open(bad, "w:gz") as tf:
                for p in sorted(stage.rglob("*")):
                    if p.is_file():
                        tf.add(p, arcname=str(p.relative_to(stage)))
                info = tarfile.TarInfo(name)
                info.type = typ
                if link:
                    info.linkname = link
                    info.size = 0
                    tf.addfile(info)
                else:
                    info.size = 1
                    tf.addfile(info, __import__("io").BytesIO(b"x"))
            if not check_archive(bad, "0.1.0"):
                print("check-release-metadata self-test FAIL: malicious %s archive accepted" % label)
                return 1
        # clean git repo / clean-tag smoke
        git(t, "init", "-q")
        git(t, "config", "user.email", "t@example.invalid")
        git(t, "config", "user.name", "t")
        (t / "README").write_text("x\n", encoding="utf-8")
        git(t, "add", ".")
        git(t, "commit", "-q", "-m", "base")
        if scan(t, require_clean=True):
            print("check-release-metadata self-test FAIL: clean repo rejected: %s" % scan(t, require_clean=True))
            return 1
        if not scan(t, require_tag=True):
            print("check-release-metadata self-test FAIL: untagged HEAD accepted")
            return 1
        git(t, "tag", "v0.1.0")
        if scan(t, require_clean=True, require_tag=True):
            print("check-release-metadata self-test FAIL: tagged clean repo rejected: %s" % scan(t, require_clean=True, require_tag=True))
            return 1
        os.environ["POLYORCH_DEV_SOURCE"] = "/tmp/dev-bin"
        if not scan(t, require_clean=True, require_tag=True):
            os.environ.pop("POLYORCH_DEV_SOURCE", None)
            print("check-release-metadata self-test FAIL: dev override env accepted")
            return 1
        os.environ.pop("POLYORCH_DEV_SOURCE", None)
        (t / ".polyorch.local.toml").write_text('source = "/tmp/dev-bin"\n', encoding="utf-8")
        if not scan(t, require_clean=True, require_tag=True):
            print("check-release-metadata self-test FAIL: local dev override accepted")
            return 1
        (t / ".polyorch.local.toml").unlink()
        (t / "untracked").write_text("x\n", encoding="utf-8")
        if not scan(t, require_clean=True, require_tag=True):
            print("check-release-metadata self-test FAIL: untracked file accepted")
            return 1
        print("check-release-metadata self-test ok: mismatch/tag/archive/checksum/dirty red, valid green")
        return 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo", default=str(ROOT))
    ap.add_argument("--version")
    ap.add_argument("--tag")
    ap.add_argument("--require-clean", action="store_true")
    ap.add_argument("--require-tag", action="store_true")
    ap.add_argument("--archive")
    ap.add_argument("--sha256")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    root = pathlib.Path(args.repo)
    bad = scan(root, version=args.version, tag=args.tag, require_clean=args.require_clean,
               require_tag=args.require_tag, archive=args.archive, checksum=args.sha256)
    if bad:
        print("check-release-metadata: %d finding(s)" % len(bad))
        for b in bad:
            print("  " + b)
        return 1
    print("check-release-metadata: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
