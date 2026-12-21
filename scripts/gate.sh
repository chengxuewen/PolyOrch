#!/usr/bin/env bash
# scripts/gate.sh -- canonical gates + suite one-shot (R1.3).
#
# PIT-19 lesson, encoded structurally: ad-hoc retyped gate probes reported
# false FAILs. The C1-C6 blocks below are embedded VERBATIM from
# .agents/memorys/conventions.md (base64, decoded at run time -- zero
# quoting drift). Refresh ONLY via: python3 scripts/gate-gen.py
#
# Each block runs in an isolated bash -c child: canonical bodies may use
# exit 1 / cd without poisoning the runner (C1 exits on failure; C5 cds
# into .agents/skills).
set -uo pipefail
cd "$(dirname "$0")/.."
CONV_ONLY=0
if [ "${1:-}" = "--conventions-only" ]; then CONV_ONLY=1; fi
rc=0
runb64() {  # runb64 <label> <base64-of-script>
    local label="$1" b64="$2" script
    script="$(printf '%s' "$b64" | base64 -d)"
    echo "=== $label ==="
    if bash -c "$script"; then echo "[PASS] $label"; else
        echo "[FAIL] $label"; rc=1
    fi
}
run() {  # run <label> <cmd...>
    local label="$1"; shift
    echo "=== $label ==="
    if "$@"; then echo "[PASS] $label"; else
        echo "[FAIL] $label (rc=$?)"; rc=1
    fi
}

# ---- C1 (verbatim from conventions.md; do not edit here) ----
runb64 "C1" \
"IyBTY29wZSBpcyB0aGUgY29udGVudCBmaWxlczogZG9jcy8gYW5kIHRoZSByZXBvc2l0b3J5LXJv"\
"b3QgZG9jdW1lbnRzIChSRUFETUUubWQsCiMgU0tJTEwubWQpLCBwbHVzIHRoZSBmdXR1cmUgc291"\
"cmNlIHRyZWUuCiMgSW5zdHJ1Y3Rpb24gYW5kIHJ1bGUgZmlsZXMgKEFHRU5UUy5tZCwgLmFnZW50"\
"cy8pIGFyZSBOT1Qgc2Nhbm5lZDogdGhleSBsZWdpdGltYXRlbHkKIyBjb250YWluIHRoZSBmb3Ji"\
"aWRkZW4gbGl0ZXJhbHMgYXMgY291bnRlci1leGFtcGxlcyAoc2VlIFBJVC0xKS4KaWYgZ3JlcCAt"\
"cnFFICdQb2x5b3JjaHxwb2x5T3JjaHxQT0xZT1JDSChbXkEtWl9dfCQpJyBkb2NzLyBSRUFETUUu"\
"bWQgU0tJTEwubWQ7IHRoZW4KICBlY2hvICJGQUlMOiB3cm9uZyBicmFuZCBjYXNpbmciOyBleGl0"\
"IDEKZWxzZSBlY2hvICJQQVNTIjsgZmk="
# ---- END C1 ----

# ---- C2 (verbatim from conventions.md; do not edit here) ----
runb64 "C2" \
"Z3JlcCAtcUYgJ0Egc2NhbGFibGUgYnVpbGQgb3JjaGVzdHJhdG9yIGZvciBwb2x5Z2xvdCBtb25v"\
"cmVwb3MuJyBkb2NzL3doaXRlcGFwZXIubWQgfHwgeyBlY2hvICJGQUlMOiBtYWluIGRlc2NyaXB0"\
"aW9uIG1pc3NpbmciOyBleGl0IDE7IH0KZ3JlcCAtcUYgJ0FkYXB0ZXItYmFzZWQgaW50ZWdyYXRp"\
"b24gZm9yIGhldGVyb2dlbmVvdXMgYnVpbGQgc3lzdGVtcywgZW52aXJvbm1lbnRzLCBhbmQgcGFj"\
"a2FnZSBtYW5hZ2Vycy4nIGRvY3Mvd2hpdGVwYXBlci5tZCB8fCB7IGVjaG8gIkZBSUw6IHN1YnRp"\
"dGxlIG1pc3NpbmciOyBleGl0IDE7IH0KZ3JlcCAtcUYgJ+mdouWQkeWkmuivreiogCBtb25vcmVw"\
"byDnmoTlj6/mianlsZXmnoTlu7rnvJbmjpLlmajjgIInIGRvY3Mvd2hpdGVwYXBlci5tZCB8fCB7"\
"IGVjaG8gIkZBSUw6IENoaW5lc2UgbWFpbiBkZXNjcmlwdGlvbiBtaXNzaW5nIjsgZXhpdCAxOyB9"\
"CiMgVGhlIHJlY29yZCBtdXN0IGRlY2xhcmUgaXRzZWxmIGZyb3plbiwgb3IgdGhlIGF1dGhvcml0"\
"eSBtb2RlbCBzaWxlbnRseSByZXZlcnRzLgpncmVwIC1xRiAnRnJvemVuIHYxLjAgcmVjb3JkJyBk"\
"b2NzL3doaXRlcGFwZXIubWQgfHwgeyBlY2hvICJGQUlMOiB3aGl0ZXBhcGVyIGFyY2hpdmUgc3Rh"\
"dHVzIG1pc3NpbmciOyBleGl0IDE7IH0KIyBkb2NzLyBtYXkgaG9sZCBhdCBpdHMgcm9vdCBvbmx5"\
"IGZvdXIgYW5jaG9yczogdGhlIGh1YiwgdGhlIGF1dGhvcml0YXRpdmUgc291cmNlLCB0aGUKIyBk"\
"ZXNpZ24gYmFzZWxpbmUsIGFuZCB0aGUgbGVhcm5pbmcgcGF0aCAodHV0b3JpYWxzLm1kLCBhZGRl"\
"ZCAyMDI2LTA5LTMwOyB0aGUgYXVkaXQgdGhhdAojIHByb21vdGVkIGl0IGlzIHRoZSAyMDI2LTEw"\
"LTA4IGRvYy1hdWRpdCkuIEV2ZXJ5dGhpbmcgZWxzZSBpcyBjbGFzc2lmaWVkIGJ5IHRoZSBzdWJk"\
"aXJlY3RvcnkKIyBpdCBsaXZlcyBpbjogZGVyaXZlZC8gKGJvdW5kIGJ5IHRoaXMgY29udmVudGlv"\
"biksIG1vZHVsZXMvIChkZXNpZ24pLCByZWZlcmVuY2UvCiMgKGV4dGVybmFsbHkgc291cmNlZCku"\
"CnB5dGhvbjMgLSA8PCdDSEVDSycKaW1wb3J0IHBhdGhsaWIsIHN5cwpET0NTID0gcGF0aGxpYi5Q"\
"YXRoKCJkb2NzIikKUk9PVF9BTExPV0VEID0geyJSRUFETUUubWQiLCAid2hpdGVwYXBlci5tZCIs"\
"ICJhcmNoaXRlY3R1cmUubWQiLCAidHV0b3JpYWxzLm1kIn0Kcm9vdF9hY3R1YWwgPSB7cC5uYW1l"\
"IGZvciBwIGluIERPQ1MuZ2xvYigiKi5tZCIpfQpzdHJheSA9IHNvcnRlZChyb290X2FjdHVhbCAt"\
"IFJPT1RfQUxMT1dFRCkKZGVyaXZlZCA9IHNvcnRlZChwLm5hbWUgZm9yIHAgaW4gKERPQ1MgLyAi"\
"ZGVyaXZlZCIpLmdsb2IoIioubWQiKSkgaWYgKERPQ1MgLyAiZGVyaXZlZCIpLmlzX2RpcigpIGVs"\
"c2UgW10KbW9kcyA9IHNvcnRlZChwLm5hbWUgZm9yIHAgaW4gKERPQ1MgLyAibW9kdWxlcyIpLmds"\
"b2IoIioubWQiKSkgaWYgKERPQ1MgLyAibW9kdWxlcyIpLmlzX2RpcigpIGVsc2UgW10KcHJpbnQo"\
"ImRvY3MvIHJvb3Q6Iiwgc29ydGVkKHJvb3RfYWN0dWFsKSkKcHJpbnQoInN0cmF5IGF0IHJvb3Q6"\
"Iiwgc3RyYXkgb3IgIm5vbmUiKQpwcmludCgiZGVyaXZlZDoiLCBkZXJpdmVkKQpwcmludCgibW9k"\
"dWxlczoiLCBtb2RzKQpvayA9IG5vdCBzdHJheSBhbmQgZGVyaXZlZCBhbmQgIjAwLW92ZXJ2aWV3"\
"Lm1kIiBpbiBtb2RzCnN5cy5leGl0KDAgaWYgb2sgZWxzZSAxKQpDSEVDSwpyYz0kPwpbICRyYyAt"\
"ZXEgMCBdICYmIGVjaG8gIlBBU1MiCmV4aXQgJHJj"
# ---- END C2 ----

# ---- C3 (verbatim from conventions.md; do not edit here) ----
runb64 "C3" \
"cHl0aG9uMyAtIDw8J1BZJwppbXBvcnQgcmUsIHBhdGhsaWIsIHN5cwpiYWQgPSBbXQpmb3IgbWQg"\
"aW4gcGF0aGxpYi5QYXRoKCJkb2NzIikucmdsb2IoIioubWQiKToKICAgIGZvciBsaW5rIGluIHJl"\
"LmZpbmRhbGwociJcXVwoKFwuL1teKV0rXC5tZClcKSIsIG1kLnJlYWRfdGV4dCgpKToKICAgICAg"\
"ICBpZiBub3QgKG1kLnBhcmVudCAvIGxpbmspLnJlc29sdmUoKS5leGlzdHMoKToKICAgICAgICAg"\
"ICAgYmFkLmFwcGVuZChmInttZH06IHtsaW5rfSIpCnByaW50KCJCUk9LRU46IiwgYmFkIG9yICJu"\
"b25lIikKc3lzLmV4aXQoMSBpZiBiYWQgZWxzZSAwKQpQWQ=="
# ---- END C3 ----

# ---- C4 (verbatim from conventions.md; do not edit here) ----
runb64 "C4" \
"IyBPbmx5IHRoZSBjYW5vbmljYWwgQ2hpbmVzZSBicmFuZCBzdHJpbmcgbWF5IHJlbWFpbiBpbiBh"\
"cnRpZmFjdHMuCiMgRXZlcnkgdGV4dCBmaWxlIGlzIHNjYW5uZWQsIGluY2x1ZGluZyBleHRlbnNp"\
"b25sZXNzIGZpbGVzIGFuZCBub24tc2NyaXB0IGV4dGVuc2lvbnMKIyAoLmNtYWtlIGV0Yy4pOyBi"\
"aW5hcmllcyAoTlVMIGJ5dGUgaW4gdGhlIGZpcnN0IDggS2lCKSBhcmUgc2tpcHBlZC4KIyAub21v"\
"LyBpcyBza2lwcGVkIGVudGlyZWx5OiBpdCBpcyB0aGUgQ2hpbmVzZS1wZXJtaXR0ZWQgem9uZSAo"\
"cGxhbnMgKyBzZXNzaW9uIHN0YXRlKS4KIyBib29rLXRvLXNraWxsIGlzIHNraXBwZWQ6IHZlbmRv"\
"cmVkIHRoaXJkLXBhcnR5IGNvZGUgd2hvc2UgQ2hpbmVzZSBzdHJpbmdzIGFyZSBGVU5DVElPTkFM"\
"CiMgREFUQSAoQ0pLIGNoYXB0ZXItaGVhZGluZyBwYXR0ZXJucyB0aGUgcGFyc2VyIG1hdGNoZXMp"\
"LCBub3QgcHJvc2UuIFRyYW5zbGF0aW5nIHRoZW0gYnJlYWtzCiMgdGhlIHBhcnNlci4gU2FtZSBy"\
"YXRpb25hbGUgYXMgZXhjbHVkaW5nIG5vZGVfbW9kdWxlcy4KIyBTa2lsbCBUUklHR0VSIFBIUkFT"\
"RVMgYXJlIHRoZSBzYW1lIGNsYXNzIG9mIGZ1bmN0aW9uYWwgZGF0YSAoMjAyNi0wOS0zMCk6IHRo"\
"ZSBDaGluZXNlCiMgcGhyYXNlcyBpbiBhIHNraWxsJ3MgZGVzY3JpcHRpb24vdHJpZ2dlciBzZWN0"\
"aW9uIG11c3QgbWF0Y2ggdGhlIHVzZXIncyBvd24gd29yZGluZyBvciB0aGUKIyBza2lsbCBuZXZl"\
"ciBhY3RpdmF0ZXMuIFRoZXkgYXJlIGFjdGl2YXRpb24gc3VyZmFjZSwgbm90IHByb3NlIC0tIHRo"\
"ZSBjb2RlJ3MgZXhlbXB0aW9uIGlzCiMgZGVsaWJlcmF0ZWx5IHRoZSBuYXJyb3cgcmVhZGluZzog"\
"YSBsaW5lIGluc2lkZSAuYWdlbnRzL3NraWxscy8qL1NLSUxMLm1kIHdob3NlIENKSyBpcwojIGVu"\
"dGlyZWx5IHdpdGhpbiBkb3VibGUgcXVvdGVzIChhIHBocmFzZSBsaXN0KSBjb3VudHMgYXMgZnVu"\
"Y3Rpb25hbCBkYXRhOyBldmVyeXRoaW5nIGVsc2UsCiMgaW5jbHVkaW5nIHRoZSByZXN0IG9mIGEg"\
"c2tpbGwgZmlsZSBhbmQgYWxsIG9mIC5hZ2VudHMvcnVsZXMvLCBzdGF5cyBFbmdsaXNoLgpweXRo"\
"b24zIC0gPDwnUFknCmltcG9ydCByZSwgcGF0aGxpYiwgc3lzCkNKSyA9IHJlLmNvbXBpbGUociJb"\
"XHU0ZTAwLVx1OWZmZl0iKQpBTExPV0VEID0gIumdouWQkeWkmuivreiogCBtb25vcmVwbyDnmoTl"\
"j6/mianlsZXmnoTlu7rnvJbmjpLlmajjgIIiCiMgLnN1cGVycG93ZXJzIGlzIHRoZSBzdWJhZ2Vu"\
"dC1kZXYgc2NyYXRjaCAoZ2l0LWlnbm9yZWQsIGhvbGRzIENoaW5lc2UgcGxhbi1leGNlcnB0CiMg"\
"YnJpZWZzIGxpa2UgLm9tbyk7IFNLSVAgZXhjbHVkZXMgYm90aC4KU0tJUCA9IHsiLmdpdCIsICJu"\
"b2RlX21vZHVsZXMiLCAiLm9tbyIsICIuc3VwZXJwb3dlcnMiLCAidGFyZ2V0IiwgIi5waXhpIiwg"\
"ImJvb2stdG8tc2tpbGwiLAogICAgICAgICIuY29kZWdyYXBoIiwgIi5yZWZpbmZvIiwgIi5ucG0t"\
"cHJlZml4IiwgIl9fcHljYWNoZV9fIn0KIyBOZXN0ZWQgZ2l0IHJlcG9zaXRvcmllcyAoZ2l0IHN1"\
"Ym1vZHVsZXMpIGFyZSB0aGlyZC1wYXJ0eSBjaGVja291dHM6IG5ldmVyIGVkaXQgb3IgZ2F0ZQoj"\
"IHRoZWlyIGNvbnRlbnQgaGVyZTsgc2tpcCBldmVyeSBmaWxlIHVuZGVyIGEgZGlyZWN0b3J5IGNv"\
"bnRhaW5pbmcgLmdpdC4KZGVmIGluX25lc3RlZF9yZXBvKHApOgogICAgY3VyID0gcGF0aGxpYi5Q"\
"YXRoKCIuIikKICAgIGZvciBwYXJ0IGluIHAucGFydHNbOi0xXToKICAgICAgICBjdXIgPSBjdXIg"\
"LyBwYXJ0CiAgICAgICAgaWYgKGN1ciAvICIuZ2l0IikuZXhpc3RzKCk6CiAgICAgICAgICAgIHJl"\
"dHVybiBUcnVlCiAgICByZXR1cm4gRmFsc2UKIyB0cmlnZ2VyLXBocmFzZSBhbGxvd2FuY2U6IGEg"\
"bGluZSB3aG9zZSBDSksgaXMgaW5zaWRlIGRvdWJsZSBxdW90ZXMgKHBocmFzZSBsaXN0cykgY291"\
"bnRzCiMgYXMgZnVuY3Rpb25hbCBkYXRhCmRlZiB0cmlnZ2Vyc19vbmx5KGxpbmUpOgogICAgc3Ry"\
"aXBwZWQgPSByZS5zdWIociciW14iXSoiJywgJycsIGxpbmUpCiAgICByZXR1cm4gbm90IENKSy5z"\
"ZWFyY2goc3RyaXBwZWQpCiMgQSBzaW5nbGUgbmFtZWQgZmlsZSwgbm90IGEgcGF0dGVybjogdGhl"\
"IENoaW5lc2UgbWlycm9yIG9mIHRoZSBmcm9udCBkb29yIChzZWUgcnVsZSAzIGFib3ZlKS4KQUxM"\
"T1dfRklMRVMgPSB7IlJFQURNRV96aC5tZCJ9CnNraXBfZmlsZXMgPSB7InBhY2thZ2UtbG9jay5q"\
"c29uIn0gfCBBTExPV19GSUxFUwpiYWQgPSBbXQpmb3IgcCBpbiBwYXRobGliLlBhdGgoIi4iKS5y"\
"Z2xvYigiKiIpOgogICAgaWYgbm90IHAuaXNfZmlsZSgpIG9yIHAubmFtZSBpbiBza2lwX2ZpbGVz"\
"OgogICAgICAgIGNvbnRpbnVlCiAgICBpZiBhbnkocGFydCBpbiBTS0lQIGZvciBwYXJ0IGluIHAu"\
"cGFydHMpOgogICAgICAgIGNvbnRpbnVlCiAgICBpZiBpbl9uZXN0ZWRfcmVwbyhwKToKICAgICAg"\
"ICBjb250aW51ZQogICAgZGF0YSA9IHAucmVhZF9ieXRlcygpCiAgICBpZiBiIlx4MDAiIGluIGRh"\
"dGFbOjgxOTJdOgogICAgICAgIGNvbnRpbnVlCiAgICBmb3IgaSwgbGluZSBpbiBlbnVtZXJhdGUo"\
"ZGF0YS5kZWNvZGUoInV0Zi04IiwgZXJyb3JzPSJpZ25vcmUiKS5zcGxpdGxpbmVzKCksIDEpOgog"\
"ICAgICAgIGlmIENKSy5zZWFyY2gobGluZSkgYW5kIEFMTE9XRUQgbm90IGluIGxpbmU6CiAgICAg"\
"ICAgICAgIGlmIHAucGFydHMgYW5kICIuYWdlbnRzIiBpbiBwLnBhcnRzIGFuZCAic2tpbGxzIiBp"\
"biBwLnBhcnRzIGFuZCB0cmlnZ2Vyc19vbmx5KGxpbmUpOgogICAgICAgICAgICAgICAgY29udGlu"\
"dWUKICAgICAgICAgICAgYmFkLmFwcGVuZChmIntwfTp7aX0iKQpwcmludCgiQ0pLIG91dHNpZGUg"\
"YWxsb3dlZCB6b25lczoiLCBiYWQgb3IgIm5vbmUiKQpzeXMuZXhpdCgxIGlmIGJhZCBlbHNlIDAp"\
"ClBZ"
# ---- END C4 ----

# ---- C5 (verbatim from conventions.md; do not edit here) ----
runb64 "C5" \
"IyBSdW4gZnJvbSB0aGUgcmVwb3NpdG9yeSByb290LiBPZmZsaW5lOyA1OCBlbnRyaWVzIGV4cGVj"\
"dGVkLgpjZCBkb2NzL3JlZmVyZW5jZS94bWFrZS1za2lsbHMgJiYgcHl0aG9uMyAtIDw8J0NISycK"\
"aW1wb3J0IGhhc2hsaWIsIHBhdGhsaWIsIHN5cwpiYWQgPSBbXQpmb3IgbGluZSBpbiBwYXRobGli"\
"LlBhdGgoIlhNQUtFLU1BTklGRVNULnNoYTI1NiIpLnJlYWRfdGV4dCgpLnNwbGl0bGluZXMoKToK"\
"ICAgIGRpZ2VzdCwgcmVsID0gbGluZS5zcGxpdCgiICAiLCAxKQogICAgcCA9IHBhdGhsaWIuUGF0"\
"aChyZWwpCiAgICBpZiBub3QgcC5pc19maWxlKCk6IGJhZC5hcHBlbmQoIk1JU1NJTkcgIiArIHJl"\
"bCkKICAgIGVsaWYgaGFzaGxpYi5zaGEyNTYocC5yZWFkX2J5dGVzKCkpLmhleGRpZ2VzdCgpICE9"\
"IGRpZ2VzdDogYmFkLmFwcGVuZCgiTU9ESUZJRUQgIiArIHJlbCkKcHJpbnQoInZlbmRvcmVkIGRy"\
"aWZ0OiIsIGJhZCBvciAibm9uZSIpCnN5cy5leGl0KDEgaWYgYmFkIGVsc2UgMCkKQ0hL"
# ---- END C5 ----

# ---- C6 (verbatim from conventions.md; do not edit here) ----
runb64 "C6" \
"IyBUaGUgcGF0dGVybiBpcyBicmFja2V0ZWQgc28gdGhpcyBmaWxlIGRvZXMgbm90IHNlbGYtbWF0"\
"Y2ggKFBJVC0xKS4KIyBTY29wZSA9IHZlcnNpb24tY29udHJvbGxlZCBmb3JtYWwgZG9jdW1lbnRz"\
"IE9OTFkuIE5ldmVyIHdpZGVuIHRoZSBzY2FuIHRvIC90bXAKIyBzY3JhdGNoLCBidWlsZCB0cmVl"\
"cywgb3IgZ2l0LWlnbm9yZWQgbG9jYWwgY29ycG9yYSAoLnJlZmluZm8vIGFuYWx5c2lzIGNoZWNr"\
"b3V0cywKIyBpbnN0YWxsZWQgLnBpeGkgc3RvcmVzKTogYWJzb2x1dGUgcGF0aHMgdGhlcmUgbGVn"\
"aXRpbWF0ZWx5IGVtYmVkIHRoZSBob3N0IG5hbWUsCiMgYW5kIHByb2JpbmcgdGhlbSBmcm9tIGlu"\
"c2lkZSB0aGUgcmVwbyBwcm9kdWNlZCB0aHJlZSBmYWxzZSBGQUlMcyBvbiAyMDI2LTA5LTIxLgpp"\
"ZiBncmVwIC1yaWxFICdbVnZdaXNpYVtFXW5naW5lJyBkb2NzLyAuYWdlbnRzLyBBR0VOVFMubWQg"\
"UkVBRE1FLm1kIFJFQURNRV96aC5tZCBTS0lMTC5tZDsgdGhlbgogIGVjaG8gIkZBSUw6IGNyb3Nz"\
"LXByb2plY3QgbmFtZSBsZWFrZWQgaW50byBhIGZvcm1hbCBkb2N1bWVudCI7IGV4aXQgMQplbHNl"\
"IGVjaG8gIlBBU1MiOyBmaQ=="
# ---- END C6 ----


# ---- suites (three-tier discipline + standalone ctest dual path) ----
if [ "$CONV_ONLY" = "0" ]; then
    run "suite: offline run.sh"     bash tests/run.sh
    if [ "${GATE_E2E:-1}" = "1" ]; then
        run "suite: e2e run.sh"     env POLYORCH_TEST_E2E=1 bash tests/run.sh
    fi
    run "suite: matrix.sh"          bash tests/matrix.sh
    if [ "${GATE_CTEST:-1}" = "1" ]; then
        run "suite: ctest standalone"   bash scripts/ctest.sh
        if [ "${GATE_E2E:-1}" = "1" ]; then
            run "suite: ctest e2e"      env POLYORCH_TEST_E2E=ON bash scripts/ctest.sh
        fi
    fi
fi

echo "================================"
if [ "$rc" -eq 0 ]; then echo "GATE: ALL GREEN"; else echo "GATE: FAILURES PRESENT (rc=$rc)"; fi
exit $rc
