#!/usr/bin/env python3
"""Build or verify the bindings release aggregate tree (example-local, stdlib only).

Usage:
  build_release.py [--workspace ROOT] [--platform linux-x64] [--version 0.1.0]
  build_release.py --verify RELEASE_ROOT
  build_release.py --self-test
"""
import argparse
import base64
import hashlib
import io
import json
import pathlib
import re
import shutil
import sys
import tarfile
import tempfile
import zipfile

ROOT = pathlib.Path(__file__).resolve().parents[3]


def sha256_bytes(data):
    return hashlib.sha256(data).hexdigest()


def sha256_file(path):
    return sha256_bytes(path.read_bytes())


def version_from_workspace(workspace):
    text = (workspace / "rust-core" / "Cargo.toml").read_text(encoding="utf-8")
    match = re.search(r'^\s*version\s*=\s*"([^"]+)"', text, re.M)
    if not match:
        raise SystemExit("cannot derive version from rust-core/Cargo.toml")
    return match.group(1)


def default_platform():
    import platform as platform_mod
    if sys.platform.startswith("linux") and platform_mod.machine() in ("x86_64", "AMD64"):
        return "linux-x64"
    return "%s-%s" % (sys.platform, platform_mod.machine())


def wheel_platform_tag(platform):
    if platform == "linux-x64":
        return "linux_x86_64"
    if platform == "linux-arm64":
        return "linux_aarch64"
    return platform.replace("-", "_")


def copy_file(src, dst):
    dst.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(src, dst)


def build_python_wheel(staging, release, version, platform):
    src_dir = staging / "python_binding" / "bindings" / "python"
    wheels = sorted(src_dir.glob("polyglot_core_python-%s-*.whl" % version))
    if len(wheels) != 1:
        raise SystemExit("expected one Python wheel in staging, found %r" % wheels)
    sdist = src_dir / ("polyglot_core_python-%s.tar.gz" % version)
    if not sdist.is_file():
        raise SystemExit("missing Python sdist: %s" % sdist)
    tag = wheel_platform_tag(platform)
    out_wheel = release / "python" / (
        "polyglot_core_python-%s-py3-none-%s.whl" % (version, tag)
    )
    out_wheel.parent.mkdir(parents=True, exist_ok=True)
    core = staging / "c_binding" / "lib" / "libpolyglot_core.so"
    if not core.is_file():
        raise SystemExit("missing patched core library in staging")
    with zipfile.ZipFile(wheels[0], "r") as zin:
        entries = {name: zin.read(name) for name in zin.namelist()}
    entries.pop("polyglot_core/.libs/libpolyglot_core.so", None)
    entries["polyglot_core/.libs/libpolyglot_core.so"] = core.read_bytes()
    wheel_meta_name = next(
        name for name in entries if name.endswith(".dist-info/WHEEL")
    )
    meta = entries[wheel_meta_name].decode("utf-8")
    meta = re.sub(r"^Root-Is-Purelib:.*$", "Root-Is-Purelib: false", meta, flags=re.M)
    meta = re.sub(r"^Tag:.*$", "Tag: py3-none-%s" % tag, meta, flags=re.M)
    entries[wheel_meta_name] = meta.encode("utf-8")
    record_name = next(name for name in entries if name.endswith(".dist-info/RECORD"))
    entries.pop(record_name, None)
    record_lines = []
    for name in sorted(entries):
        digest = base64.urlsafe_b64encode(hashlib.sha256(entries[name]).digest()).rstrip(b"=").decode("ascii")
        record_lines.append("%s,sha256=%s,%d" % (name, digest, len(entries[name])))
    record_lines.append("%s,," % record_name)
    entries[record_name] = ("\n".join(record_lines) + "\n").encode("utf-8")
    with zipfile.ZipFile(out_wheel, "w", compression=zipfile.ZIP_DEFLATED) as zout:
        for name in sorted(entries):
            zout.writestr(name, entries[name])
    copy_file(sdist, release / "python" / sdist.name)
    return [out_wheel, release / "python" / sdist.name]


def build_csharp_package(staging, release, version, platform):
    src_dir = staging / "csharp_binding" / "bindings" / "csharp"
    nupkgs = sorted(src_dir.glob("PolyglotCSharp.%s.nupkg" % version))
    if len(nupkgs) != 1:
        raise SystemExit("expected one C# nupkg in staging, found %r" % nupkgs)
    out = release / "csharp" / nupkgs[0].name
    out.parent.mkdir(parents=True, exist_ok=True)
    core = staging / "c_binding" / "lib" / "libpolyglot_core.so"
    with zipfile.ZipFile(nupkgs[0], "r") as zin:
        entries = {name: zin.read(name) for name in zin.namelist()}
    entries["runtimes/%s/native/libpolyglot_core.so" % platform] = core.read_bytes()
    with zipfile.ZipFile(out, "w", compression=zipfile.ZIP_DEFLATED) as zout:
        for name in sorted(entries):
            zout.writestr(name, entries[name])
    return [out]


def build_node_package(staging, release, version, platform):
    src_dir = staging / "node_binding" / "bindings" / "node"
    tarballs = sorted(src_dir.glob("polyglot-node-binding-%s.tgz" % version))
    if len(tarballs) != 1:
        raise SystemExit("expected one Node tgz in staging, found %r" % tarballs)
    addon = src_dir / "polyglot_core.node"
    core = staging / "c_binding" / "lib" / "libpolyglot_core.so.1"
    if not addon.is_file() or not core.is_file():
        raise SystemExit("missing patched Node addon/core in staging")
    out = release / "node" / tarballs[0].name
    out.parent.mkdir(parents=True, exist_ok=True)
    entries = []
    with tarfile.open(tarballs[0], "r:gz") as tin:
        for member in tin.getmembers():
            data = tin.extractfile(member).read() if member.isfile() else None
            entries.append((member, data))
    prefix_dir = "package/prebuilds/%s/" % platform
    entries.append((None, (prefix_dir + "polyglot_core.node", addon.read_bytes())))
    entries.append((None, (prefix_dir + "libpolyglot_core.so.1", core.read_bytes())))
    with tarfile.open(out, "w:gz") as tout:
        for member, data in entries:
            if member is None:
                name, payload = data
                info = tarfile.TarInfo(name)
                info.size = len(payload)
                info.mode = 0o644
                info.mtime = 0
                tout.addfile(info, io.BytesIO(payload))
            elif member.isfile():
                info = tarfile.TarInfo(member.name)
                info.size = len(data)
                info.mode = member.mode or 0o644
                info.mtime = 0
                tout.addfile(info, io.BytesIO(data))
            elif member.isdir():
                info = tarfile.TarInfo(member.name)
                info.type = tarfile.DIRTYPE
                info.mode = member.mode or 0o755
                info.mtime = 0
                tout.addfile(info)
    return [out]


def build_web_package(workspace, staging, release, platform):
    src_static = staging / "web_ui" / "bindings" / "web" / "static"
    src_server = staging / "web_ui" / "bindings" / "web" / "server.mjs"
    if not src_static.is_dir() or not src_server.is_file():
        raise SystemExit("missing staged web static/server artifacts")
    web_out = release / "web"
    shutil.copytree(src_static, web_out / "static")
    copy_file(src_server, web_out / "server.mjs")
    # Assemble self-contained bridge: node loader + prebuild addon/core.
    copy_file(workspace / "bindings" / "node" / "src" / "index.mjs", web_out / "node" / "src" / "index.mjs")
    prebuild = web_out / "node" / "prebuilds" / platform
    prebuild.mkdir(parents=True, exist_ok=True)
    copy_file(
        staging / "node_binding" / "bindings" / "node" / "polyglot_core.node",
        prebuild / "polyglot_core.node",
    )
    copy_file(
        staging / "c_binding" / "lib" / "libpolyglot_core.so.1",
        prebuild / "libpolyglot_core.so.1",
    )
    return [p for p in web_out.rglob("*") if p.is_file()]


def build_release(workspace, platform, version):
    staging = workspace / "dist" / "install" / "bindings"
    if not staging.is_dir():
        raise SystemExit("staging root missing; run `run task:install_all` first: %s" % staging)
    release = workspace / "dist" / "release" / "bindings" / platform / version
    if release.exists():
        shutil.rmtree(release)
    release.mkdir(parents=True)
    produced = []
    for sdk in ("cpp_util", "c_binding", "cpp_binding"):
        src = staging / sdk
        if not src.is_dir():
            raise SystemExit("missing staged SDK prefix: %s" % sdk)
        shutil.copytree(src, release / sdk)
        produced.extend(p for p in (release / sdk).rglob("*") if p.is_file())
    produced.extend(build_python_wheel(staging, release, version, platform))
    produced.extend(build_csharp_package(staging, release, version, platform))
    produced.extend(build_node_package(staging, release, version, platform))
    crate_src = staging / "rust_core" / "bindings" / "rust" / ("polyglot_core-%s.crate" % version)
    if not crate_src.is_file():
        raise SystemExit("missing Rust crate in staging: %s" % crate_src)
    crate_out = release / "rust" / crate_src.name
    copy_file(crate_src, crate_out)
    produced.append(crate_out)
    produced.extend(build_web_package(workspace, staging, release, platform))
    licenses = release / "licenses"
    for name, src in (
        ("LICENSE", workspace / "LICENSE"),
        ("rust-core.LICENSE", workspace / "rust-core" / "LICENSE"),
        ("cpp-util.LICENSE", workspace / "cpp-util" / "LICENSE"),
    ):
        copy_file(src, licenses / name)
        produced.append(licenses / name)

    artifacts = []
    for path in sorted(p for p in produced if p.is_file()):
        rel = path.relative_to(release).as_posix()
        artifacts.append({
            "path": rel,
            "size": path.stat().st_size,
            "sha256": sha256_file(path),
        })
    manifest = {
        "schemaVersion": 1,
        "workspace": "bindings-example",
        "product": "bindings",
        "platform": platform,
        "version": version,
        "packages": {
            "cpp_util": {"kind": "sdk-directory", "path": "cpp_util", "ecosystem": "cmake"},
            "c_binding": {"kind": "sdk-directory", "path": "c_binding", "ecosystem": "cmake"},
            "cpp_binding": {"kind": "sdk-directory", "path": "cpp_binding", "ecosystem": "cmake"},
            "python": {"kind": "wheel+sdist", "path": "python", "ecosystem": "pypi"},
            "csharp": {"kind": "nupkg", "path": "csharp", "ecosystem": "nuget"},
            "node": {"kind": "npm-tarball", "path": "node", "ecosystem": "npm"},
            "rust": {
                "kind": "crate",
                "path": "rust",
                "ecosystem": "cargo",
                "dependency": {"env": "POLYORCH_CPP_UTIL_SDK", "path": "cpp_util"},
            },
            "web": {"kind": "static+server", "path": "web", "ecosystem": "web"},
        },
        "artifacts": artifacts,
    }
    manifest_path = release / "manifest.json"
    manifest_path.write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    components = []
    for artifact in artifacts:
        if artifact["path"].startswith(("licenses/", "manifest.json")):
            continue
        components.append({
            "type": "library",
            "name": artifact["path"],
            "version": version,
            "hashes": [{"alg": "SHA-256", "content": artifact["sha256"]}],
        })
    sbom = {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "metadata": {
            "component": {
                "type": "application",
                "name": "bindings-example",
                "version": version,
            }
        },
        "components": components,
    }
    (release / "sbom.cdx.json").write_text(
        json.dumps(sbom, indent=2, sort_keys=True) + "\n", encoding="utf-8"
    )
    checksum_lines = []
    for path in sorted(p for p in release.rglob("*") if p.is_file() and p.name != "checksums.sha256"):
        rel = path.relative_to(release).as_posix()
        checksum_lines.append("%s  %s" % (sha256_file(path), rel))
    (release / "checksums.sha256").write_text("\n".join(checksum_lines) + "\n", encoding="utf-8")
    return release



def verify_packages(release, manifest):
    platform = manifest.get("platform")
    version = manifest.get("version")
    packages = manifest.get("packages")
    if not platform or not version or not isinstance(packages, dict):
        raise SystemExit("release manifest is missing platform/version/packages")
    tag = wheel_platform_tag(platform)
    py_dir = release / "python"
    wheels = sorted(py_dir.glob("polyglot_core_python-%s-py3-none-%s.whl" % (version, tag)))
    if len(wheels) != 1:
        raise SystemExit("missing platform Python wheel for %s/%s" % (platform, version))
    with zipfile.ZipFile(wheels[0], "r") as z:
        names = set(z.namelist())
        if "polyglot_core/.libs/libpolyglot_core.so" not in names:
            raise SystemExit("Python wheel missing bundled core library")
        if not any(n.endswith(".dist-info/RECORD") for n in names):
            raise SystemExit("Python wheel missing RECORD")
    if not any(py_dir.glob("polyglot_core_python-%s.tar.gz" % version)):
        raise SystemExit("missing Python sdist")
    cs_dir = release / "csharp"
    nupkgs = sorted(cs_dir.glob("PolyglotCSharp.%s.nupkg" % version))
    if len(nupkgs) != 1:
        raise SystemExit("missing C# nupkg")
    with zipfile.ZipFile(nupkgs[0], "r") as z:
        names = set(z.namelist())
        if "runtimes/%s/native/libpolyglot_core.so" % platform not in names:
            raise SystemExit("C# nupkg missing RID native core")
        if not any(n.endswith("PolyglotCSharp.dll") for n in names):
            raise SystemExit("C# nupkg missing managed assembly")
    node_dir = release / "node"
    tarballs = sorted(node_dir.glob("polyglot-node-binding-%s.tgz" % version))
    if len(tarballs) != 1:
        raise SystemExit("missing Node tarball")
    with tarfile.open(tarballs[0], "r:gz") as tin:
        names = set(tin.getnames())
    if "package/prebuilds/%s/polyglot_core.node" % platform not in names:
        raise SystemExit("Node tarball missing prebuilt addon")
    if "package/prebuilds/%s/libpolyglot_core.so.1" % platform not in names:
        raise SystemExit("Node tarball missing native core")
    crate = release / "rust" / ("polyglot_core-%s.crate" % version)
    if not crate.is_file():
        raise SystemExit("missing Rust crate")
    web = release / "web"
    for rel in (
        "static/index.html",
        "static/app.css",
        "static/app.js",
        "static/package.json",
        "server.mjs",
        "node/src/index.mjs",
        "node/prebuilds/%s/polyglot_core.node" % platform,
        "node/prebuilds/%s/libpolyglot_core.so.1" % platform,
    ):
        if not (web / rel).is_file():
            raise SystemExit("web release package missing %s" % rel)
    for name in ("LICENSE", "rust-core.LICENSE", "cpp-util.LICENSE"):
        if not (release / "licenses" / name).is_file():
            raise SystemExit("release missing license %s" % name)


def verify_release(release):
    manifest_path = release / "manifest.json"
    if not manifest_path.is_file():
        raise SystemExit("missing release manifest: %s" % manifest_path)
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    verify_packages(release, manifest)
    artifacts = manifest.get("artifacts")
    if not isinstance(artifacts, list) or not artifacts:
        raise SystemExit("release manifest has no artifacts")
    for artifact in artifacts:
        path = release / artifact["path"]
        if not path.is_file():
            raise SystemExit("manifest artifact missing: %s" % artifact["path"])
        if path.stat().st_size != artifact["size"] or sha256_file(path) != artifact["sha256"]:
            raise SystemExit("manifest digest mismatch: %s" % artifact["path"])
    checksum_path = release / "checksums.sha256"
    if not checksum_path.is_file():
        raise SystemExit("missing checksums.sha256")
    checksums = {}
    for line in checksum_path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        digest, rel = line.split("  ", 1)
        checksums[rel] = digest
    for path in release.rglob("*"):
        if not path.is_file() or path.name == "checksums.sha256":
            continue
        rel = path.relative_to(release).as_posix()
        if checksums.get(rel) != sha256_file(path):
            raise SystemExit("checksum mismatch or unlisted file: %s" % rel)
    sbom = json.loads((release / "sbom.cdx.json").read_text(encoding="utf-8"))
    if sbom.get("bomFormat") != "CycloneDX" or not sbom.get("components"):
        raise SystemExit("invalid or empty SBOM")
    for artifact in artifacts:
        if artifact["path"].startswith(("licenses/", "manifest.json")):
            continue
        found = any(
            comp.get("name") == artifact["path"]
            and any(h.get("content") == artifact["sha256"] for h in comp.get("hashes", []))
            for comp in sbom["components"]
        )
        if not found:
            raise SystemExit("SBOM missing artifact digest: %s" % artifact["path"])
    return manifest


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-release-selftest-") as tmp:
        root = pathlib.Path(tmp)
        (root / "python").mkdir()
        wheel = root / "python" / "polyglot_core_python-0.1.0-py3-none-linux_x86_64.whl"
        with zipfile.ZipFile(wheel, "w") as z:
            z.writestr("polyglot_core/.libs/libpolyglot_core.so", "core")
            z.writestr("polyglot_core-0.1.0.dist-info/RECORD", "record")
        (root / "python" / "polyglot_core_python-0.1.0.tar.gz").write_bytes(b"sdist")
        (root / "csharp").mkdir()
        with zipfile.ZipFile(root / "csharp" / "PolyglotCSharp.0.1.0.nupkg", "w") as z:
            z.writestr("runtimes/linux-x64/native/libpolyglot_core.so", "core")
            z.writestr("lib/net8.0/PolyglotCSharp.dll", "dll")
        (root / "node").mkdir()
        import io as _io
        with tarfile.open(root / "node" / "polyglot-node-binding-0.1.0.tgz", "w:gz") as t:
            for name in (
                "package/prebuilds/linux-x64/polyglot_core.node",
                "package/prebuilds/linux-x64/libpolyglot_core.so.1",
            ):
                payload = b"node"
                info = tarfile.TarInfo(name)
                info.size = len(payload)
                t.addfile(info, _io.BytesIO(payload))
        (root / "rust").mkdir()
        (root / "rust" / "polyglot_core-0.1.0.crate").write_bytes(b"crate")
        web = root / "web"
        for rel in (
            "static/index.html", "static/app.css", "static/app.js", "static/package.json",
            "server.mjs", "node/src/index.mjs",
            "node/prebuilds/linux-x64/polyglot_core.node",
            "node/prebuilds/linux-x64/libpolyglot_core.so.1",
        ):
            (web / rel).parent.mkdir(parents=True, exist_ok=True)
            (web / rel).write_text("x", encoding="utf-8")
        for name in ("LICENSE", "rust-core.LICENSE", "cpp-util.LICENSE"):
            (root / "licenses").mkdir(exist_ok=True)
            (root / "licenses" / name).write_text("license", encoding="utf-8")
        artifacts = []
        for path in sorted(p for p in root.rglob("*") if p.is_file()):
            rel = path.relative_to(root).as_posix()
            artifacts.append({"path": rel, "size": path.stat().st_size, "sha256": sha256_file(path)})
        manifest = {
            "schemaVersion": 1,
            "workspace": "bindings-example",
            "platform": "linux-x64",
            "version": "0.1.0",
            "packages": {"python": {"path": "python"}},
            "artifacts": artifacts,
        }
        (root / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")
        sbom = {"bomFormat": "CycloneDX", "specVersion": "1.5", "version": 1, "components": [
            {"type": "library", "name": artifact["path"], "version": "0.1.0",
             "hashes": [{"alg": "SHA-256", "content": artifact["sha256"]}]}
            for artifact in artifacts if not artifact["path"].startswith("licenses/")
        ]}
        (root / "sbom.cdx.json").write_text(json.dumps(sbom), encoding="utf-8")
        lines = []
        for path in sorted(p for p in root.rglob("*") if p.is_file() and p.name != "checksums.sha256"):
            lines.append("%s  %s" % (sha256_file(path), path.relative_to(root).as_posix()))
        (root / "checksums.sha256").write_text("\n".join(lines) + "\n", encoding="utf-8")
        verify_release(root)
        # Missing bundled native fails package verification.
        saved = wheel.read_bytes()
        with zipfile.ZipFile(wheel, "w") as z:
            z.writestr("polyglot_core-0.1.0.dist-info/RECORD", "record")
        try:
            verify_release(root)
        except SystemExit as exc:
            if "bundled core" not in str(exc):
                raise
        else:
            raise SystemExit("self-test failed: wheel without native accepted")
        wheel.write_bytes(saved)
        nupkg = root / "csharp" / "PolyglotCSharp.0.1.0.nupkg"
        saved = nupkg.read_bytes()
        with zipfile.ZipFile(nupkg, "w") as z:
            z.writestr("lib/net8.0/PolyglotCSharp.dll", "dll")
        try:
            verify_release(root)
        except SystemExit as exc:
            if "RID native" not in str(exc):
                raise
        else:
            raise SystemExit("self-test failed: nupkg without native accepted")
        nupkg.write_bytes(saved)
        node_tgz = root / "node" / "polyglot-node-binding-0.1.0.tgz"
        saved = node_tgz.read_bytes()
        with tarfile.open(node_tgz, "w:gz") as t:
            payload = b"node"
            info = tarfile.TarInfo("package/prebuilds/linux-x64/polyglot_core.node")
            info.size = len(payload)
            t.addfile(info, _io.BytesIO(payload))
        try:
            verify_release(root)
        except SystemExit as exc:
            if "Node tarball missing native core" not in str(exc):
                raise
        else:
            raise SystemExit("self-test failed: node tgz without native accepted")
        node_tgz.write_bytes(saved)
        web_index = root / "web" / "static" / "index.html"
        saved = web_index.read_bytes()
        web_index.unlink()
        try:
            verify_release(root)
        except SystemExit as exc:
            if "web release package missing" not in str(exc):
                raise
        else:
            raise SystemExit("self-test failed: web without index accepted")
        web_index.write_bytes(saved)
        lines = []
        for path in sorted(p for p in root.rglob("*") if p.is_file() and p.name != "checksums.sha256"):
            lines.append("%s  %s" % (sha256_file(path), path.relative_to(root).as_posix()))
        (root / "checksums.sha256").write_text("\n".join(lines) + "\n", encoding="utf-8")
        (root / "python" / "polyglot_core_python-0.1.0.tar.gz").write_text("tampered", encoding="utf-8")
        try:
            verify_release(root)
        except SystemExit as exc:
            if "digest mismatch" not in str(exc) and "checksum mismatch" not in str(exc):
                raise
        else:
            raise SystemExit("self-test failed: tampered artifact was accepted")
    print("build_release self-test: PASS")


def main(argv):
    parser = argparse.ArgumentParser()
    parser.add_argument("--workspace", default=str(ROOT))
    parser.add_argument("--platform", default=default_platform())
    parser.add_argument("--version", default=None)
    parser.add_argument("--verify", default=None)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args(argv)
    if args.self_test:
        self_test()
        return 0
    if args.verify:
        manifest = verify_release(pathlib.Path(args.verify))
        print("build_release verify: ok (%d artifacts)" % len(manifest["artifacts"]))
        return 0
    workspace = pathlib.Path(args.workspace).resolve()
    version = args.version or version_from_workspace(workspace)
    release = build_release(workspace, args.platform, version)
    manifest = verify_release(release)
    print("build_release: built %s (%d artifacts)" % (release, len(manifest["artifacts"])))
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
