#!/usr/bin/env bash
# check.sh -- local tri-state gate registry; `--list` is the single leg census.
# Every leg reports ok/skip/fail via scripts/lib/gate-protocol.sh; strict turns required skip red.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 2
source scripts/lib/gate-protocol.sh
source scripts/lib/gate-runner.sh

LEGS=(
  gate-i18n
  i18n-selftest
  skill-lint
  gate-agents
  gate-mcp
  numbering
  context-budget
  memory-digest
  doc-links
  check-promises
  scripts-lint
  generated-tracked
  manifest
  tree-hygiene
  commit-shape
  gate-selftest
  rule-ref-lint
  inventory
  ruling-evidence
  agents-links
  quotas
  doc-recon
  entry
  conventions
  ci-workflows
  quarantine
  gate-evidence
  tests-layout
  licenses
  schema-drafts
  schema-golden
  diagnostics
  doc-examples
  protocol-fixtures
  workspace-fixtures
  quickjs
  agentskit-boundary
  mcp-probe
)
OPTIONAL_LEGS=(
  "mcp-probe|MCP servers not provisioned on this host|maintainer|run: ./polyorch.sh mcp setup"
)

usage() {
  cat <<'EOF'
usage: bash scripts/check.sh [--strict] [--list] [leg...]
  --strict   require the full registry; a skip on a required leg is fail
  --list     print the single leg census
  leg...     partial local run of named legs
env:
  POLYORCH_GATE_REPORT_DIR=<dir>   write results.tsv, summary.txt, per-leg logs
  POLYORCH_COMMIT_RANGE=<A..B>     commit-shape range checked instead of HEAD
  POLYORCH_GATE_VERBOSE=1          show logs for passing legs
EOF
}

leg_run_cmd() {
  local desc="$1"; shift
  local out rc
  out="$("$@" 2>&1)"; rc=$?
  [ -n "$out" ] && printf '%s\n' "$out"
  if [ "$rc" -eq 0 ]; then gate_ok "$desc"; else gate_fail "$desc failed (exit $rc)"; fi
}

leg_commit_shape() {
  local range="${POLYORCH_COMMIT_RANGE:-}" commits=() c
  if [ -n "$range" ]; then
    mapfile -t commits < <(git rev-list "$range" 2>/dev/null)
    if [ "${#commits[@]}" -le 0 ]; then gate_fail "commit range '$range' resolved to no commits"; fi
    for c in "${commits[@]}"; do
      if ! git log -1 --format=%B "$c" | bash scripts/check-commit-shape.sh >/dev/null 2>&1; then
        gate_fail "commit $c violates commit shape (C9)"
      fi
    done
    gate_ok "${#commits[@]} commits checked"
  else
    if ! git log -1 --format=%B | bash scripts/check-commit-shape.sh >/dev/null 2>&1; then
      gate_fail "HEAD commit violates commit shape (C9)"
    fi
    gate_ok "HEAD checked"
  fi
}

leg_mcp_probe() {
  local missing=""
  [ -x scripts/agents/.npm-prefix/node_modules/.bin/codegraph ] || missing="$missing codegraph"
  [ -x scripts/agents/.npm-prefix/node_modules/.bin/playwright-mcp ] || missing="$missing playwright-mcp"
  [ -d .agents/.pixi/envs/serena ] || missing="$missing serena-env"
  [ -x .agents/.pixi/envs/default/bin/basic-memory ] || missing="$missing basic-memory"
  if [ -n "$missing" ]; then
    gate_skip "MCP servers not provisioned on this host:$missing" "run: ./polyorch.sh mcp setup"
  fi
  local memory_server
  memory_server="$(python3 scripts/agents/memory_descriptor.py --server 2>/dev/null || true)"
  leg_run_cmd "MCP server handshakes + browser probe" bash -c "python3 scripts/agents/mcp_probe.py local-codegraph && python3 scripts/agents/mcp_probe.py local-serena && python3 scripts/agents/mcp_probe.py local-playwright && if [ -n '$memory_server' ]; then python3 scripts/agents/mcp_probe.py '$memory_server'; fi"
}

run_leg() {
  local leg="$1"
  case "$leg" in
    gate-i18n) leg_run_cmd "C4 i18n check" bash scripts/gate-i18n.sh ;;
    i18n-selftest) leg_run_cmd "i18n self-test" bash scripts/gate-i18n.sh --self-test ;;
    skill-lint) leg_run_cmd "skills activation check" bash -c 'python3 scripts/agents/skills-links.py --self-test && python3 scripts/agents/skills-links.py check' ;;
    gate-agents) leg_run_cmd "agent layer checks" bash -c 'python3 scripts/agents/agents-cli.py check && python3 scripts/agents/agent-lint.py && python3 scripts/agents/test_agents.py && python3 scripts/agents/test_mcp_usage_cli.py && python3 scripts/agents/test_memory_mcp.py' ;;
    gate-mcp) leg_run_cmd "MCP server/rule lock" python3 scripts/agents/gate-mcp.py ;;
    numbering) leg_run_cmd "memory numbering" bash scripts/check-numbering.sh ;;
    context-budget) leg_run_cmd "context budget" bash scripts/gate-context-budget.sh ;;
    memory-digest) leg_run_cmd "memory digest" bash scripts/gate-memory-digest.sh ;;
    doc-links) leg_run_cmd "docs links" bash -c 'python3 scripts/check-docs-links.py --self-test && python3 scripts/check-docs-links.py' ;;
    check-promises) leg_run_cmd "doc promises" bash -c 'python3 scripts/check-promises.py --self-test && python3 scripts/check-promises.py' ;;
    scripts-lint) leg_run_cmd "scripts lint" python3 scripts/scripts_lint.py ;;
    generated-tracked) leg_run_cmd "generated tracked" python3 scripts/agents/check-generated-tracked.py ;;
    manifest) leg_run_cmd "manifest discipline" python3 scripts/agents/check-manifest.py ;;
    tree-hygiene) leg_run_cmd "tracked tree hygiene" bash -c 'python3 scripts/check-tree-hygiene.py --self-test && python3 scripts/check-tree-hygiene.py' ;;
    commit-shape) leg_commit_shape ;;
    gate-selftest) leg_run_cmd "gate protocol selftest" bash scripts/gate-selftest.sh ;;
    rule-ref-lint) leg_run_cmd "rule reference lint" bash -c 'python3 scripts/agents/rule-ref-lint.py --self-test && python3 scripts/agents/rule-ref-lint.py' ;;
    inventory) leg_run_cmd "governance inventory drift" bash -c 'python3 scripts/agents/check-inventory.py --self-test && python3 scripts/agents/check-inventory.py' ;;
    ruling-evidence) leg_run_cmd "decision evidence floor" bash scripts/gate-ruling-evidence.sh ;;
    agents-links) leg_run_cmd "agent local paths and links" bash -c 'python3 scripts/check-agents-links.py --self-test && python3 scripts/check-agents-links.py' ;;
    quotas) leg_run_cmd "role/team/MCP quotas" bash -c 'python3 scripts/agents/check-quotas.py --self-test && python3 scripts/agents/check-quotas.py' ;;
    doc-recon) leg_run_cmd "doc stale-copy recon" bash scripts/gate-doc-recon.sh ;;
    entry) leg_run_cmd "entry front door contract" bash scripts/check-entry.sh ;;
    mcp-probe) leg_mcp_probe ;;
    conventions) leg_run_cmd "C1/C2/C5/C6 conventions" bash -c 'python3 scripts/check-conventions.py --self-test && python3 scripts/check-conventions.py' ;;
    ci-workflows) leg_run_cmd "CI workflow pins/permissions/attestations" bash -c 'python3 scripts/ci/check-ci-workflows.py --self-test && python3 scripts/ci/check-ci-workflows.py && python3 scripts/ci/verify-attestation.py --self-test && python3 scripts/ci/check-docker-buildx.py --self-test && bash scripts/ci/test-attestation.sh' ;;
    quarantine) leg_run_cmd "quarantine contract" bash -c 'python3 scripts/ci/check-quarantine.py --self-test && python3 scripts/ci/check-quarantine.py' ;;
    gate-evidence) leg_run_cmd "gate evidence ledger" bash -c 'python3 scripts/ci/check-gate-evidence.py --self-test && python3 scripts/ci/check-gate-evidence.py' ;;
    tests-layout) leg_run_cmd "tests layout contract" bash -c 'python3 scripts/ci/check-tests-layout.py --self-test && python3 scripts/ci/check-tests-layout.py' ;;
    licenses) leg_run_cmd "license inventory" bash -c 'python3 scripts/ci/check-licenses.py --self-test && python3 scripts/ci/check-licenses.py' ;;
    schema-drafts) leg_run_cmd "schema drafts" bash -c 'python3 scripts/ci/validate-schemas.py --self-test && python3 scripts/ci/validate-schemas.py' ;;
    schema-golden) leg_run_cmd "schema golden freeze" bash -c 'python3 scripts/ci/check-schema-golden.py --self-test && python3 scripts/ci/check-schema-golden.py' ;;
    diagnostics) leg_run_cmd "diagnostic registry/contract" bash -c 'python3 scripts/ci/check-diagnostics.py --self-test && python3 scripts/ci/check-diagnostics.py' ;;
    doc-examples) leg_run_cmd "doc examples" bash -c 'python3 scripts/ci/check-doc-examples.py --self-test && python3 scripts/ci/check-doc-examples.py' ;;
    protocol-fixtures) leg_run_cmd "protocol frozen fixtures" bash -c 'python3 scripts/ci/check-protocol-fixtures.py --self-test && python3 scripts/ci/check-protocol-fixtures.py' ;;
    workspace-fixtures) leg_run_cmd "workspace/benchmark fixtures" bash -c 'python3 scripts/ci/validate-workspace-fixtures.py --self-test && python3 scripts/ci/validate-workspace-fixtures.py' ;;
    quickjs) leg_run_cmd "QuickJS vendor pin" bash -c 'python3 scripts/ci/check-quickjs.py --self-test && python3 scripts/ci/check-quickjs.py' ;;
    agentskit-boundary) leg_run_cmd "AgentsKit license/pin boundary" bash -c 'python3 scripts/ci/check-agentskit-boundary.py --self-test && python3 scripts/ci/check-agentskit-boundary.py' ;;
    *) gate_fail "unknown leg '$leg'" ;;
  esac
}

run_current_leg() { run_leg "$GATE_LEG"; }

strict=0; list_mode=0; legs=()
for arg in "$@"; do
  case "$arg" in
    --list) list_mode=1 ;;
    --strict) strict=1 ;;
    -h|--help) usage; exit 0 ;;
    --*) echo "check.sh: unknown option '$arg'" >&2; exit 2 ;;
    *) legs+=("$arg") ;;
  esac
done
case "${CI:-0}" in 1|true|TRUE|yes) strict=1 ;; esac
if [ "$list_mode" = "1" ]; then printf '%s\n' "${LEGS[@]}"; exit 0; fi
if [ "$strict" = "1" ] && [ "${#legs[@]}" -gt 0 ]; then
  echo "check.sh: --strict requires the full registry (no subset)" >&2; exit 2
fi
if [ "${#legs[@]}" -eq 0 ]; then legs=("${LEGS[@]}"); fi
WORKDIR="$(mktemp -d "${TMPDIR:-/tmp}/polyorch-check.XXXXXX")" || exit 2
trap 'rm -rf "$WORKDIR"' EXIT
REPORT_DIR="${POLYORCH_GATE_REPORT_DIR:-}"
if [ -n "$REPORT_DIR" ]; then
  mkdir -p "$REPORT_DIR" || exit 2
  RESULTS_FILE="$REPORT_DIR/results.tsv"
else
  RESULTS_FILE="$WORKDIR/results.tsv"
fi
gate_runner_init "$strict" "$RESULTS_FILE" "$WORKDIR" "$REPORT_DIR"
for leg in "${legs[@]}"; do
  meta=""; req=required
  for e in "${OPTIONAL_LEGS[@]}"; do
    if [ "${e%%|*}" = "$leg" ]; then req=optional; meta="${e#*|}"; fi
  done
  gate_runner_run_leg "$leg" "$req" "$meta" run_current_leg
done
if [ -n "$REPORT_DIR" ]; then
  gate_runner_summary | tee "$REPORT_DIR/summary.txt"; rc=${PIPESTATUS[0]}
else
  gate_runner_summary; rc=$?
fi
exit "$rc"
