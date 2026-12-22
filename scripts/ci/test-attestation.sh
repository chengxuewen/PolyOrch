#!/usr/bin/env bash
# Offline attestation verifier + wrapper behavior tests (T2A2-5).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
export PATH_USED="$PATH"

python3 - "$TMP" <<'PY'
import base64, hashlib, json, pathlib, sys
t = pathlib.Path(sys.argv[1])
artifact = t / "artifact.tar.gz"
artifact.write_bytes(b"release artifact\n")
digest = hashlib.sha256(artifact.read_bytes()).hexdigest()
statement = {
    "_type": "https://in-toto.io/Statement/v1",
    "subject": [{"name": "artifact.tar.gz", "digest": {"sha256": digest}}],
    "predicateType": "https://slsa.dev/provenance/v1",
    "predicate": {
        "buildDefinition": {
            "buildType": "https://actions.github.io/buildtypes/workflow/v1",
            "externalParameters": {"workflow": {
                "repository": "https://github.com/polyorch/polyorch",
                "path": ".github/workflows/release.yml",
                "ref": "refs/tags/v0.1.0"}},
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
(t / "bundle.json").write_text(json.dumps(bundle))
(t / "trusted_root.json").write_text(json.dumps({
    "mediaType": "application/vnd.dev.sigstore.trustedroot+json;version=0.1", "tlogs": []}))
PY

mkdir -p "$TMP/bin"
cat > "$TMP/bin/gh" <<'GHEOF'
#!/bin/sh
printf '%s\n' "$*" >> "$GH_LOG"
case "$*" in
  *"--bundle"*"--custom-trusted-root"*"--repo polyorch/polyorch"*"--signer-workflow polyorch/polyorch/.github/workflows/release.yml"*) ;;
  *) echo "missing verifier flags: $*" >&2; exit 9 ;;
esac
bundle=""
while [ $# -gt 0 ]; do
  if [ "$1" = "--bundle" ]; then bundle="$2"; shift 2; else shift; fi
done
grep -q valid-sig "$bundle" || { echo "bad signature" >&2; exit 8; }
printf '[]\n'
GHEOF
chmod 755 "$TMP/bin/gh"
export GH_LOG="$TMP/gh.log"
export PATH="$TMP/bin:$PATH_USED"

WRAPPER="$ROOT/tools/polyorch"
ART="$TMP/artifact.tar.gz"
BUNDLE="$TMP/bundle.json"
ROOTFILE="$TMP/trusted_root.json"

# Valid offline verify delegates to gh with bundle/trusted-root/identity flags.
"$WRAPPER" --verify-attestation "$ART" --bundle "$BUNDLE" --trusted-root "$ROOTFILE" \
  --repository polyorch/polyorch --workflow .github/workflows/release.yml >"$TMP/verify.out"
grep -q '"verified": true' "$TMP/verify.out"
grep -q -- '--custom-trusted-root' "$GH_LOG"
grep -q -- '--signer-workflow polyorch/polyorch/.github/workflows/release.yml' "$GH_LOG"

# Print works from bundle only and does not invoke gh.
: > "$GH_LOG"
"$WRAPPER" --print-attestation "$ART" --bundle "$BUNDLE" --trusted-root "$ROOTFILE" \
  --repository polyorch/polyorch --workflow .github/workflows/release.yml >"$TMP/print.out"
grep -q '"printedOnly": true' "$TMP/print.out"
[ ! -s "$GH_LOG" ]

# Wrong repo/workflow and missing files fail closed.
if "$WRAPPER" --verify-attestation "$ART" --bundle "$BUNDLE" --trusted-root "$ROOTFILE" \
  --repository evil/polyorch --workflow .github/workflows/release.yml >/dev/null 2>&1; then
  echo "wrong repo accepted"; exit 1
fi
if "$WRAPPER" --verify-attestation "$ART" --bundle "$BUNDLE" --trusted-root "$ROOTFILE" \
  --repository polyorch/polyorch --workflow .github/workflows/evil.yml >/dev/null 2>&1; then
  echo "wrong workflow accepted"; exit 1
fi
if "$WRAPPER" --verify-attestation "$ART" --bundle "$TMP/missing.json" --trusted-root "$ROOTFILE" \
  --repository polyorch/polyorch --workflow .github/workflows/release.yml >/dev/null 2>&1; then
  echo "missing bundle accepted"; exit 1
fi

# Tampered artifact rejected by digest check.
cp "$ART" "$TMP/artifact.orig"
printf 'tampered\n' >> "$ART"
if "$WRAPPER" --verify-attestation "$ART" --bundle "$BUNDLE" --trusted-root "$ROOTFILE" \
  --repository polyorch/polyorch --workflow .github/workflows/release.yml >/dev/null 2>&1; then
  echo "tampered artifact accepted"; exit 1
fi
mv "$TMP/artifact.orig" "$ART"

# Tampered signature rejected by verifier.
python3 - "$BUNDLE" "$TMP/bad-bundle.json" <<'PY'
import json, pathlib, sys
d = json.loads(pathlib.Path(sys.argv[1]).read_text())
d["dsseEnvelope"]["signatures"][0]["sig"] = "tampered-sig"
pathlib.Path(sys.argv[2]).write_text(json.dumps(d))
PY
if "$WRAPPER" --verify-attestation "$ART" --bundle "$TMP/bad-bundle.json" --trusted-root "$ROOTFILE" \
  --repository polyorch/polyorch --workflow .github/workflows/release.yml >/dev/null 2>&1; then
  echo "tampered signature accepted"; exit 1
fi

# Core wrapper has no hard gh dependency: dev override still executes without gh.
EMPTY="$TMP/emptybin"; mkdir -p "$EMPTY"
OUT="$(cd "$ROOT" && PATH="$EMPTY:/usr/bin:/bin" POLYORCH_DEV_SOURCE=/bin/echo "$WRAPPER" hello)"
[ "$OUT" = "hello" ]
# Optional verify without gh fails with verifier-missing code.
set +e
NOGH_OUT="$(cd "$ROOT" && PATH="$EMPTY:/usr/bin:/bin" "$WRAPPER" --verify-attestation "$ART" \
  --bundle "$BUNDLE" --trusted-root "$ROOTFILE" --repository polyorch/polyorch \
  --workflow .github/workflows/release.yml 2>&1)"
NOGH_RC=$?
set -e
[ "$NOGH_RC" -eq 1 ]
case "$NOGH_OUT" in *POLYORCH_ATTESTATION_VERIFIER_MISSING*) ;; *) echo "missing verifier code: $NOGH_OUT"; exit 1;; esac

echo "test-attestation: ok (valid/print green; tampered/missing/identity/no-gh red)"
