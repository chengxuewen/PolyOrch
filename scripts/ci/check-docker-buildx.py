#!/usr/bin/env python3
"""Check Docker buildx commands/scripts for digest-pinned images and buildx
provenance/SBOM attestations (source: Docker buildx attestations docs)."""
import argparse
import re
import sys
import tempfile
import pathlib

FORBIDDEN = [
    (re.compile(r"(?<!@)sha256:[0-9a-f]{64}"), "bare sha256 without image reference context"),
]


def check_text(text):
    bad = []
    if "buildx build" not in text:
        bad.append("missing `docker buildx build` invocation")
    if not re.search(r"--attest[ =]type=provenance[,=]", text) and "--provenance" not in text:
        bad.append("missing buildx provenance attestation flag")
    if not re.search(r"--attest[ =]type=sbom", text) and "--sbom" not in text:
        bad.append("missing buildx SBOM attestation flag")
    if not re.search(r"@sha256:[0-9a-f]{64}", text):
        bad.append("no digest-pinned image reference (@sha256:<64 hex>)")
    if re.search(r"\bFROM\s+[^\s@]+:latest\b", text):
        bad.append("floating :latest base image")
    if re.search(r"buildx build[^\n]*--push", text) and not re.search(r"--iidfile|imagetools inspect", text):
        bad.append("push without recording image digest (iidfile/imagetools inspect)")
    return bad


def self_test():
    good = (
        "docker buildx build --push --attest type=provenance,mode=max "
        "--attest type=sbom --iidfile dist/image.digest "
        "--tag registry.example/polyorch@sha256:" + "a" * 64 + " ."
    )
    assert not check_text(good), check_text(good)
    bads = [
        good.replace("--attest type=provenance,mode=max ", ""),
        good.replace("--attest type=sbom ", ""),
        good.replace("@sha256:" + "a" * 64, ":latest"),
        good.replace("--iidfile dist/image.digest ", ""),
    ]
    for i, bad in enumerate(bads):
        assert check_text(bad), "planted case %d not caught" % i
    print("check-docker-buildx self-test ok: digest+provenance+sbom flags required, planted gaps red")
    return 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("path", nargs="?")
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    if not args.path:
        print("check-docker-buildx: no path given (use --self-test or a build script)")
        return 2
    bad = check_text(pathlib.Path(args.path).read_text(encoding="utf-8", errors="ignore"))
    if bad:
        print("check-docker-buildx: %d finding(s)" % len(bad))
        for b in bad:
            print("  " + b)
        return 1
    print("check-docker-buildx: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
