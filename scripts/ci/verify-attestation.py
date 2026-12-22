#!/usr/bin/env python3
"""Offline-aware GitHub Artifact Attestations verifier adapter + print helper.

Structural checks (bundle JSON, in-toto/SLSA subject digest, repository/workflow
identity, trusted-root presence) run locally. Cryptographic Sigstore/chain
verification is fail-closed delegated to `gh attestation verify` with
`--bundle` and `--custom-trusted-root` (offline verifier path), never to a
custom crypto implementation.
"""
import argparse
import base64
import hashlib
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile


def fail(code, message):
    print(json.dumps({"ok": False, "code": code, "error": message}, sort_keys=True))
    return 1


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def normalize_repo(value):
    value = (value or "").strip()
    for prefix in ("https://github.com/", "http://github.com/", "github.com/"):
        if value.startswith(prefix):
            value = value[len(prefix):]
    return value.strip("/")


def load_bundle(path):
    try:
        bundle = json.loads(pathlib.Path(path).read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        raise ValueError("attestation bundle is missing or invalid JSON: %s" % exc)
    if not isinstance(bundle, dict):
        raise ValueError("attestation bundle must be a JSON object")
    env = bundle.get("dsseEnvelope")
    if not isinstance(env, dict):
        raise ValueError("bundle missing dsseEnvelope")
    if env.get("payloadType") != "application/vnd.in-toto+json":
        raise ValueError("dsseEnvelope.payloadType must be in-toto JSON")
    sigs = env.get("signatures")
    if not isinstance(sigs, list) or not sigs or not all(
        isinstance(s, dict) and isinstance(s.get("sig"), str) and s["sig"].strip()
        for s in sigs
    ):
        raise ValueError("bundle missing non-empty DSSE signature")
    raw = env.get("payload")
    if not isinstance(raw, str) or not raw:
        raise ValueError("bundle missing DSSE payload")
    try:
        statement = json.loads(base64.b64decode(raw, validate=True).decode("utf-8"))
    except Exception as exc:
        raise ValueError("bundle payload is not base64 JSON: %s" % exc)
    if not isinstance(statement, dict):
        raise ValueError("statement must be a JSON object")
    if statement.get("_type") != "https://in-toto.io/Statement/v1":
        raise ValueError("statement _type must be in-toto Statement v1")
    if statement.get("predicateType") != "https://slsa.dev/provenance/v1":
        raise ValueError("predicateType must be SLSA provenance v1")
    return bundle, statement


def statement_identity(statement):
    predicate = statement.get("predicate")
    if not isinstance(predicate, dict):
        raise ValueError("statement missing SLSA predicate")
    build = predicate.get("buildDefinition")
    if not isinstance(build, dict):
        raise ValueError("attestation missing buildDefinition")
    ext = build.get("externalParameters")
    if not isinstance(ext, dict):
        raise ValueError("attestation missing externalParameters")
    workflow = ext.get("workflow")
    if not isinstance(workflow, dict):
        raise ValueError("attestation missing workflow external parameter")
    repo = normalize_repo(workflow.get("repository"))
    path = workflow.get("path")
    if not repo or not isinstance(path, str) or not path:
        raise ValueError("attestation missing workflow repository/path")
    return {
        "repository": repo,
        "workflow": path.lstrip("/"),
        "ref": workflow.get("ref"),
        "buildType": build.get("buildType"),
        "predicateType": statement.get("predicateType"),
    }


def check_subject(statement, artifact_path):
    subjects = statement.get("subject")
    if not isinstance(subjects, list) or not subjects:
        raise ValueError("attestation statement missing subject")
    actual = sha256_file(artifact_path)
    for subject in subjects:
        digest = subject.get("digest") if isinstance(subject, dict) else None
        if isinstance(digest, dict) and digest.get("sha256") == actual:
            return actual
    raise ValueError("artifact digest does not match attestation subject")


def check_trusted_root(path):
    if not path:
        raise ValueError("--trusted-root is required for offline verification")
    p = pathlib.Path(path)
    if not p.is_file():
        raise ValueError("trusted root file is missing: %s" % path)
    try:
        root = json.loads(p.read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        raise ValueError("trusted root is not valid JSON: %s" % exc)
    if not isinstance(root, dict) or "mediaType" not in root:
        raise ValueError("trusted root missing mediaType (trusted_root.json format)")
    return root


def run_gh(artifact, bundle, trusted_root, repository, workflow):
    gh = shutil.which("gh")
    if not gh:
        raise RuntimeError(
            "POLYORCH_ATTESTATION_VERIFIER_MISSING: install GitHub CLI `gh` for Sigstore/attestation verification"
        )
    cmd = [
        gh,
        "attestation",
        "verify",
        str(artifact),
        "--bundle",
        str(bundle),
        "--custom-trusted-root",
        str(trusted_root),
        "--repo",
        repository,
        "--signer-workflow",
        "%s/%s" % (repository, workflow),
        "--predicate-type",
        "https://slsa.dev/provenance/v1",
        "--format",
        "json",
    ]
    proc = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    if proc.returncode != 0:
        detail = (proc.stderr or proc.stdout).strip()[:2000]
        raise RuntimeError("attestation verification rejected: %s" % detail)
    try:
        return json.loads(proc.stdout) if proc.stdout.strip() else []
    except ValueError:
        return []


def evaluate(artifact, bundle, trusted_root, repository, workflow):
    artifact = pathlib.Path(artifact)
    if not artifact.is_file():
        raise ValueError("artifact is missing: %s" % artifact)
    bundle_doc, statement = load_bundle(bundle)
    digest = check_subject(statement, artifact)
    ident = statement_identity(statement)
    expected_repo = normalize_repo(repository)
    if not expected_repo:
        raise ValueError("--repository <owner/repo> is required")
    if not workflow:
        raise ValueError("--workflow <path> is required")
    expected_workflow = workflow.lstrip("/")
    if ident["repository"] != expected_repo:
        raise ValueError(
            "attestation repository mismatch: expected %s, got %s"
            % (expected_repo, ident["repository"])
        )
    if ident["workflow"] != expected_workflow:
        raise ValueError(
            "attestation workflow mismatch: expected %s, got %s"
            % (expected_workflow, ident["workflow"])
        )
    root = check_trusted_root(trusted_root) if trusted_root else None
    return {
        "ok": True,
        "artifact": str(artifact),
        "artifactSha256": digest,
        "repository": ident["repository"],
        "workflow": ident["workflow"],
        "ref": ident["ref"],
        "predicateType": ident["predicateType"],
        "buildType": ident["buildType"],
        "bundle": str(bundle),
        "trustedRoot": str(trusted_root) if trusted_root else None,
        "trustedRootMediaType": root.get("mediaType") if root else None,
        "signatures": len(bundle_doc["dsseEnvelope"]["signatures"]),
    }


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-attest-") as tmp:
        t = pathlib.Path(tmp)
        artifact = t / "artifact.tar.gz"
        artifact.write_bytes(b"release artifact\n")
        digest = sha256_file(artifact)
        statement = {
            "_type": "https://in-toto.io/Statement/v1",
            "subject": [{"name": "artifact.tar.gz", "digest": {"sha256": digest}}],
            "predicateType": "https://slsa.dev/provenance/v1",
            "predicate": {
                "buildDefinition": {
                    "buildType": "https://actions.github.io/buildtypes/workflow/v1",
                    "externalParameters": {
                        "workflow": {
                            "repository": "https://github.com/polyorch/polyorch",
                            "path": ".github/workflows/release.yml",
                            "ref": "refs/tags/v0.1.0",
                        }
                    },
                },
                "runDetails": {"builder": {"id": "https://github.com/actions/runner"}},
            },
        }
        bundle = {
            "mediaType": "application/vnd.dev.sigstore.bundle+json;version=0.2",
            "dsseEnvelope": {
                "payloadType": "application/vnd.in-toto+json",
                "payload": base64.b64encode(json.dumps(statement).encode()).decode(),
                "signatures": [{"sig": "valid-sig"}],
            },
        }
        root = t / "trusted_root.json"
        root.write_text(json.dumps({"mediaType": "application/vnd.dev.sigstore.trustedroot+json;version=0.1", "tlogs": []}))
        bundle_path = t / "bundle.json"
        bundle_path.write_text(json.dumps(bundle))
        fake = t / "gh"
        fake.write_text(
            "#!/bin/sh\n"
            'printf "%s\\n" "$*" >> "' + str(t / "gh.log") + '"\n'
            'case "$*" in *"--bundle"*"--custom-trusted-root"*"--repo polyorch/polyorch"*"--signer-workflow polyorch/polyorch/.github/workflows/release.yml"*) ;; *) echo missing-flags >&2; exit 9;; esac\n'
            'bundle=""\n'
            'while [ $# -gt 0 ]; do if [ "$1" = "--bundle" ]; then bundle="$2"; shift 2; else shift; fi; done\n'
            "grep -q valid-sig \"$bundle\" || { echo bad-sig >&2; exit 8; }\n"
            "printf '[]\\n'\n"
        )
        fake.chmod(0o755)
        old_path = os.environ.get("PATH", "")
        os.environ["PATH"] = str(t) + ":" + old_path
        try:
            meta = evaluate(artifact, bundle_path, root, "polyorch/polyorch", ".github/workflows/release.yml")
            assert meta["ok"] and meta["artifactSha256"] == digest
            run_gh(artifact, bundle_path, root, "polyorch/polyorch", ".github/workflows/release.yml")
            assert "attestation verify" in (t / "gh.log").read_text()

            # Tampered artifact rejected before verifier.
            (t / "tampered").write_bytes(b"tampered\n")
            try:
                evaluate(t / "tampered", bundle_path, root, "polyorch/polyorch", ".github/workflows/release.yml")
                raise AssertionError("tampered artifact accepted")
            except ValueError as exc:
                assert "digest" in str(exc)
            # Wrong predicate type rejected locally.
            wrong_stmt = json.loads(json.dumps(statement))
            wrong_stmt["predicateType"] = "https://example.invalid/other/v1"
            wrong_bundle = json.loads(json.dumps(bundle))
            wrong_bundle["dsseEnvelope"]["payload"] = base64.b64encode(json.dumps(wrong_stmt).encode()).decode()
            wrong_path = t / "wrong-predicate.json"
            wrong_path.write_text(json.dumps(wrong_bundle))
            try:
                evaluate(artifact, wrong_path, root, "polyorch/polyorch", ".github/workflows/release.yml")
                raise AssertionError("wrong predicate accepted")
            except ValueError:
                pass
            # Wrong repo/workflow rejected.
            for repo, wf in (("evil/polyorch", ".github/workflows/release.yml"), ("polyorch/polyorch", ".github/workflows/evil.yml")):
                try:
                    evaluate(artifact, bundle_path, root, repo, wf)
                    raise AssertionError("wrong identity accepted")
                except ValueError:
                    pass
            # Missing bundle/trusted-root rejected.
            for b, r in ((t / "missing.json", root), (bundle_path, t / "missing-root.json")):
                try:
                    evaluate(artifact, b, r, "polyorch/polyorch", ".github/workflows/release.yml")
                    raise AssertionError("missing file accepted")
                except ValueError:
                    pass
            # Tampered signature rejected by verifier.
            bad = json.loads(bundle_path.read_text())
            bad["dsseEnvelope"]["signatures"][0]["sig"] = "tampered-sig"
            bad_path = t / "bad-bundle.json"
            bad_path.write_text(json.dumps(bad))
            try:
                evaluate(artifact, bad_path, root, "polyorch/polyorch", ".github/workflows/release.yml")
                run_gh(artifact, bad_path, root, "polyorch/polyorch", ".github/workflows/release.yml")
                raise AssertionError("tampered signature accepted")
            except RuntimeError as exc:
                assert "rejected" in str(exc)
            # No gh in PATH fails closed (no hard dependency for core wrapper).
            empty = t / "emptybin"
            empty.mkdir()
            os.environ["PATH"] = str(empty)
            try:
                evaluate(artifact, bundle_path, root, "polyorch/polyorch", ".github/workflows/release.yml")
                run_gh(artifact, bundle_path, root, "polyorch/polyorch", ".github/workflows/release.yml")
                raise AssertionError("missing gh accepted")
            except RuntimeError as exc:
                assert "VERIFIER_MISSING" in str(exc)
        finally:
            os.environ["PATH"] = old_path
        print("verify-attestation self-test ok: valid/print green; tampered/missing/identity/no-gh red")
    return 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    ap.add_argument("--print", action="store_true")
    ap.add_argument("--artifact")
    ap.add_argument("--bundle")
    ap.add_argument("--trusted-root")
    ap.add_argument("--repository")
    ap.add_argument("--workflow")
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    try:
        meta = evaluate(args.artifact, args.bundle, args.trusted_root, args.repository, args.workflow)
        if not args.print:
            verified = run_gh(args.artifact, args.bundle, args.trusted_root, normalize_repo(args.repository), args.workflow.lstrip("/"))
            meta["verified"] = True
            meta["verifierOutput"] = verified
        else:
            meta["verified"] = False
            meta["printedOnly"] = True
        print(json.dumps(meta, sort_keys=True))
        return 0
    except ValueError as exc:
        return fail("POLYORCH_ATTESTATION_INVALID", str(exc))
    except RuntimeError as exc:
        msg = str(exc)
        if "VERIFIER_MISSING" in msg:
            return fail("POLYORCH_ATTESTATION_VERIFIER_MISSING", msg)
        return fail("POLYORCH_ATTESTATION_VERIFY_FAILED", msg)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
