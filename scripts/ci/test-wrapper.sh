#!/usr/bin/env bash
# test-wrapper.sh -- wrapper pre-download/mode/cache/extraction/reverify negative proofs (T1B-1).
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
WRAPPER="$ROOT/tools/polyorch"
T="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-wrapper-test.XXXXXX")"
trap 'rm -rf "$T"' EXIT
fail() { echo "test-wrapper FAIL: $*" >&2; exit 1; }
pass=0
ok() { pass=$((pass+1)); }

make_release() { # dir version binary
  local dir="$1" ver="$2" bin="$3"
  local base="$dir/v$ver"
  mkdir -p "$base"
  local stage="$T/stage-$ver-$$-$RANDOM"
  rm -rf "$stage"; mkdir -p "$stage"
  cp "$bin" "$stage/polyorch"; chmod 755 "$stage/polyorch"
  printf '%s\n' "$ver" > "$stage/.polyorch-version"
  tar -C "$stage" -czf "$base/polyorch-v$ver-x86_64-unknown-linux-gnu.tar.gz" polyorch .polyorch-version
  ( cd "$base" && sha256sum "polyorch-v$ver-x86_64-unknown-linux-gnu.tar.gz" > "polyorch-v$ver-x86_64-unknown-linux-gnu.tar.gz.sha256" )
  rm -rf "$stage"
}
make_ws() { # dir version requirement
  local ws="$1" ver="$2" req="$3"
  mkdir -p "$ws"
  cat > "$ws/polyorch.toml" <<TOML
[workspace]
name = "app"
schema = 1
polyorch = "$req"
TOML
  [ -z "$ver" ] || printf '%s\n' "$ver" > "$ws/.polyorch-version"
}
fake_bin() { # path output-tag
  local p="$1" tag="$2"
  cat > "$p" <<EOF
#!/usr/bin/env bash
echo "FAKE:$tag:\$*"
EOF
  chmod 755 "$p"
}

RELEASES="$T/releases-base"
mkdir -p "$RELEASES"
FAKE="$T/fake-polyorch"
fake_bin "$FAKE" main
make_release "$RELEASES" 0.1.0 "$FAKE"

WS="$T/ws"
make_ws "$WS" 0.1.0 ">=0.1,<0.2"
CACHE="$T/cache"
BASEURL="file://$RELEASES"

# 1. valid download/extract/cache/run + args pass-through
out="$(cd "$WS" && POLYORCH_CACHE_DIR="$CACHE" POLYORCH_RELEASE_BASE_URL="$BASEURL" bash "$WRAPPER" list --json)" || fail "valid wrapper run failed"
case "$out" in *"FAKE:main:list --json"*) ;; *) fail "args not passed: $out" ;; esac
[ "$(stat -c '%a' "$CACHE")" = "700" ] || fail "cache dir not 0700"
[ "$(stat -c '%a' "$CACHE/v0.1.0-x86_64-unknown-linux-gnu")" = "700" ] || fail "install dir not 0700"
[ "$(ls "$CACHE" | grep -c '^\.tmp\.')" = "0" ] || fail "temp dir left after success"
ok

# 2. cached execution works offline (unreachable base URL)
out="$(cd "$WS" && POLYORCH_CACHE_DIR="$CACHE" POLYORCH_RELEASE_BASE_URL="file://$T/does-not-exist" bash "$WRAPPER" build x)" || fail "offline cached run failed"
case "$out" in *"FAKE:main:build x"*) ;; *) fail "offline args wrong: $out" ;; esac
ok

# 3. tampered cached binary is rejected before execution
printf 'tamper\n' >> "$CACHE/v0.1.0-x86_64-unknown-linux-gnu/polyorch"
if out="$(cd "$WS" && POLYORCH_CACHE_DIR="$CACHE" bash "$WRAPPER" list 2>&1)"; then fail "tampered cache executed: $out"; fi
case "$out" in *POLYORCH_WRAPPER_CACHE_CORRUPT*) ;; *) fail "tampered cache diagnostic missing: $out" ;; esac
ok

# 4. checksum mismatch rejected, no install/temp left, unverified bytes never executed
rm -rf "$CACHE"; mkdir -p "$CACHE"
BADREL="$T/rel-bad-sum"
make_release "$BADREL" 0.1.0 "$FAKE"
printf '0%.0s' {1..64} > "$BADREL/v0.1.0/polyorch-v0.1.0-x86_64-unknown-linux-gnu.tar.gz.sha256"
# checksum file needs filename token
sed -i 's/$/  polyorch-v0.1.0-x86_64-unknown-linux-gnu.tar.gz/' "$BADREL/v0.1.0/polyorch-v0.1.0-x86_64-unknown-linux-gnu.tar.gz.sha256"
if out="$(cd "$WS" && POLYORCH_CACHE_DIR="$CACHE" POLYORCH_RELEASE_BASE_URL="file://$BADREL" bash "$WRAPPER" list 2>&1)"; then fail "checksum mismatch accepted"; fi
case "$out" in *POLYORCH_WRAPPER_CHECKSUM_MISMATCH*) ;; *) fail "checksum mismatch diagnostic missing: $out" ;; esac
[ ! -e "$CACHE/v0.1.0-x86_64-unknown-linux-gnu" ] || fail "install exists after checksum failure"
[ "$(ls -A "$CACHE" | grep -c '^\.tmp\.')" = "0" ] || fail "temp left after checksum failure"
ok

# 5. malicious archive cases rejected with no install/temp
python3 - "$FAKE" "$T" <<'PY'
import io, pathlib, sys, tarfile
fake, tmp = sys.argv[1], pathlib.Path(sys.argv[2])
data = pathlib.Path(fake).read_bytes()
cases = {
    "symlink": (tarfile.SYMTYPE, "evil", "polyorch"),
    "hardlink": (tarfile.LNKTYPE, "evil", "polyorch"),
    "traversal": (tarfile.REGTYPE, "../escape", None),
    "absolute": (tarfile.REGTYPE, "/tmp/absolute-escape", None),
}
for label, (typ, name, link) in cases.items():
    d = tmp / ("mal-" + label) / "v0.1.0"
    d.mkdir(parents=True, exist_ok=True)
    arc = d / "polyorch-v0.1.0-x86_64-unknown-linux-gnu.tar.gz"
    with tarfile.open(arc, "w:gz") as tf:
        info = tarfile.TarInfo("polyorch"); info.size = len(data); info.mode = 0o755
        tf.addfile(info, io.BytesIO(data))
        info = tarfile.TarInfo(name); info.type = typ
        if link:
            info.linkname = link; info.size = 0
            tf.addfile(info)
        else:
            info.size = 1
            tf.addfile(info, io.BytesIO(b"x"))
    import hashlib
    h = hashlib.sha256(arc.read_bytes()).hexdigest()
    (d / (arc.name + ".sha256")).write_text(f"{h}  {arc.name}\n", encoding="utf-8")
PY
for label in symlink hardlink traversal absolute; do
  rm -rf "$CACHE"; mkdir -p "$CACHE"
  if out="$(cd "$WS" && POLYORCH_CACHE_DIR="$CACHE" POLYORCH_RELEASE_BASE_URL="file://$T/mal-$label" bash "$WRAPPER" list 2>&1)"; then fail "malicious $label archive accepted: $out"; fi
  case "$out" in *POLYORCH_WRAPPER_ARCHIVE_UNSAFE*) ;; *) fail "malicious $label wrong diagnostic: $out" ;; esac
  [ ! -e "$CACHE/v0.1.0-x86_64-unknown-linux-gnu" ] || fail "$label install exists"
  [ "$(ls -A "$CACHE" | grep -c '^\.tmp\.')" = "0" ] || fail "$label temp left"
done
ok

# 6. pre-download rejections: locked dev override, version requirement mismatch, frozen missing cache
rm -rf "$CACHE"; mkdir -p "$CACHE"
FAKEBIN="$T/fakebin"; mkdir -p "$FAKEBIN"
cat > "$FAKEBIN/curl" <<EOF
#!/usr/bin/env bash
touch "$T/download-attempted"
exit 7
EOF
cat > "$FAKEBIN/wget" <<EOF
#!/usr/bin/env bash
touch "$T/download-attempted"
exit 7
EOF
chmod 755 "$FAKEBIN/curl" "$FAKEBIN/wget"
rm -f "$T/download-attempted"
if out="$(cd "$WS" && PATH="$FAKEBIN:$PATH" POLYORCH_CACHE_DIR="$CACHE" POLYORCH_RELEASE_BASE_URL="$BASEURL" bash "$WRAPPER" --locked --source "$FAKE" list 2>&1)"; then fail "locked --source accepted"; fi
case "$out" in *POLYORCH_FROZEN_DEV_OVERRIDE_REJECTED*) ;; *) fail "locked --source diagnostic wrong: $out" ;; esac
[ ! -e "$T/download-attempted" ] || fail "download attempted before locked dev-override rejection"
if out="$(cd "$WS" && PATH="$FAKEBIN:$PATH" POLYORCH_CACHE_DIR="$CACHE" bash "$WRAPPER" --frozen list 2>&1)"; then fail "frozen cache miss accepted"; fi
case "$out" in *POLYORCH_WRAPPER_FROZEN_CACHE_MISS*) ;; *) fail "frozen cache miss diagnostic wrong: $out" ;; esac
[ ! -e "$T/download-attempted" ] || fail "download attempted under --frozen"
WSBAD="$T/ws-badver"; make_ws "$WSBAD" 0.1.9 ">=0.1,<0.2"
# requirement mismatch: pinned 0.1.9 satisfies; create a truly mismatched requirement
make_ws "$WSBAD" 0.1.9 ">=0.2,<0.3"
if out="$(cd "$WSBAD" && PATH="$FAKEBIN:$PATH" POLYORCH_CACHE_DIR="$CACHE" bash "$WRAPPER" list 2>&1)"; then fail "version requirement mismatch accepted"; fi
case "$out" in *POLYORCH_CONFIG_POLYORCH_VERSION_UNSATISFIED*) ;; *) fail "version mismatch diagnostic wrong: $out" ;; esac
[ ! -e "$T/download-attempted" ] || fail "download attempted before version check"
# Optional .polyorch-version absent: env version must still satisfy the workspace requirement pre-download.
rm -rf "$CACHE"; mkdir -p "$CACHE"; rm -f "$T/download-attempted"
WSNOVER="$T/ws-nover-check"; make_ws "$WSNOVER" "" ">=0.1,<0.2"
if out="$(cd "$WSNOVER" && PATH="$FAKEBIN:$PATH" POLYORCH_CACHE_DIR="$CACHE" POLYORCH_WRAPPER_VERSION=0.9.0 bash "$WRAPPER" list 2>&1)"; then fail "version requirement mismatch without version file accepted"; fi
case "$out" in *POLYORCH_CONFIG_POLYORCH_VERSION_UNSATISFIED*) ;; *) fail "no-file version mismatch diagnostic wrong: $out" ;; esac
[ ! -e "$T/download-attempted" ] || fail "download attempted before no-file version check"
ok

# 7. optional .polyorch-version: absent uses POLYORCH_WRAPPER_VERSION env
rm -rf "$CACHE"; mkdir -p "$CACHE"
WSNOV="$T/ws-nover"; make_ws "$WSNOV" "" ">=0.1,<0.2"
out="$(cd "$WSNOV" && POLYORCH_CACHE_DIR="$CACHE" POLYORCH_RELEASE_BASE_URL="$BASEURL" POLYORCH_WRAPPER_VERSION=0.1.0 bash "$WRAPPER" list)" || fail "optional version fallback failed"
case "$out" in *"FAKE:main:list"*) ;; *) fail "optional version output wrong: $out" ;; esac
ok

# 8. dev override precedence CLI > env > local file; all execute without download
rm -rf "$CACHE"; mkdir -p "$CACHE"
SRC_CLI="$T/src-cli"; SRC_ENV="$T/src-env"; SRC_LOCAL="$T/src-local"
fake_bin "$SRC_CLI" cli; fake_bin "$SRC_ENV" env; fake_bin "$SRC_LOCAL" local
printf 'source = "%s"\n' "$SRC_LOCAL" > "$WS/.polyorch.local.toml"
out="$(cd "$WS" && PATH="$FAKEBIN:$PATH" POLYORCH_CACHE_DIR="$CACHE" POLYORCH_DEV_SOURCE="$SRC_ENV" POLYORCH_RELEASE_BASE_URL="$BASEURL" bash "$WRAPPER" --source "$SRC_CLI" list 2>&1)" || fail "cli source failed"
case "$out" in *"FAKE:cli:"*"list"*) ;; *) fail "cli source precedence wrong: $out" ;; esac
out="$(cd "$WS" && PATH="$FAKEBIN:$PATH" POLYORCH_CACHE_DIR="$CACHE" POLYORCH_DEV_SOURCE="$SRC_ENV" POLYORCH_RELEASE_BASE_URL="$BASEURL" bash "$WRAPPER" list 2>&1)" || fail "env source failed"
case "$out" in *"FAKE:env:list"*) ;; *) fail "env source precedence wrong: $out" ;; esac
out="$(cd "$WS" && PATH="$FAKEBIN:$PATH" POLYORCH_CACHE_DIR="$CACHE" POLYORCH_RELEASE_BASE_URL="$BASEURL" bash "$WRAPPER" list 2>&1)" || fail "local source failed"
case "$out" in *"FAKE:local:list"*) ;; *) fail "local source wrong: $out" ;; esac
rm -f "$WS/.polyorch.local.toml"
[ ! -e "$T/download-attempted" ] || fail "download attempted during dev override"
ok

# 9. --manifest from outside workspace
rm -rf "$CACHE"; mkdir -p "$CACHE"
out="$(cd "$T" && POLYORCH_CACHE_DIR="$CACHE" POLYORCH_RELEASE_BASE_URL="$BASEURL" bash "$WRAPPER" --manifest "$WS/polyorch.toml" list --json)" || fail "manifest outside cwd failed"
case "$out" in *"FAKE:main:--manifest $WS/polyorch.toml list --json"*) ;; *) fail "manifest args wrong: $out" ;; esac
ok

# 10. interrupted download leaves no temp/install (signal cleanup)
rm -rf "$CACHE"; mkdir -p "$CACHE"
SLOWBIN="$T/slowbin"; mkdir -p "$SLOWBIN"
cat > "$SLOWBIN/curl" <<'EOF'
#!/usr/bin/env bash
# write partial output then sleep so the wrapper can be interrupted
out=""
while [ "$#" -gt 0 ]; do case "$1" in -o) out="$2"; shift 2 ;; *) shift ;; esac; done
[ -n "$out" ] && printf 'partial' > "$out"
sleep 30
EOF
chmod 755 "$SLOWBIN/curl"
( cd "$WS" && exec env PATH="$SLOWBIN:$PATH" POLYORCH_CACHE_DIR="$CACHE" bash "$WRAPPER" list >/dev/null 2>&1 ) &
pid=$!
for _ in $(seq 1 50); do [ "$(ls -A "$CACHE" | grep -c '^\.tmp\.')" != "0" ] && break; sleep 0.1; done
kill -TERM "$pid" 2>/dev/null
wait "$pid" 2>/dev/null
[ "$(ls -A "$CACHE" | grep -c '^\.tmp\.')" = "0" ] || fail "temp left after interrupted download"
[ ! -e "$CACHE/v0.1.0-x86_64-unknown-linux-gnu" ] || fail "install exists after interrupted download"
ok

# 11. concurrent wrapper calls serialize and both succeed with one install
rm -rf "$CACHE"; mkdir -p "$CACHE"
r1="$T/r1.log"; r2="$T/r2.log"
( cd "$WS" && POLYORCH_CACHE_DIR="$CACHE" POLYORCH_RELEASE_BASE_URL="$BASEURL" bash "$WRAPPER" list >"$r1" 2>&1 ) &
p1=$!
( cd "$WS" && POLYORCH_CACHE_DIR="$CACHE" POLYORCH_RELEASE_BASE_URL="$BASEURL" bash "$WRAPPER" build >"$r2" 2>&1 ) &
p2=$!
wait "$p1" || fail "concurrent run 1 failed: $(cat "$r1")"
wait "$p2" || fail "concurrent run 2 failed: $(cat "$r2")"
grep -q 'FAKE:main:list' "$r1" || fail "concurrent run 1 output wrong"
grep -q 'FAKE:main:build' "$r2" || fail "concurrent run 2 output wrong"
if [ "$(ls -A "$CACHE" | grep -c '^\.tmp\.')" != "0" ]; then ls -la "$CACHE"; fail "temp left after concurrent runs"; fi
ok

echo "test-wrapper: PASS ($pass groups)"
