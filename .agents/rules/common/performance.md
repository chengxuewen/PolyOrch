# Performance & Context Discipline

## Context window management

- Avoid spending the last 20% of context on large cross-cutting refactors or long debugging
  sessions; split work into reviewable slices.
- Keep resident instructions under the context budget enforced by
  `python3 scripts/context-budget-check.py`.
- Model/tier routing notes live in `.opencode/agent-model-tiers.md`; do not duplicate provider
  aliases in rules or skills.

## CMake / build performance

- Always configure and build out of tree; never write `CMakeCache.txt` or `CMakeFiles/` into the
  source tree.
- Prefer targeted case runs (`cmake -P tests/cases/<case>.cmake`) during iteration; run the full
  suites only at the verification boundary.
- Keep test fixtures hermetic and prefer capability gates (`# requires:`) over ad-hoc skips.
- Measure before optimizing: pair any performance change with a reproducible command/output.

## Runnable check

```bash
# Verify: no in-source configure/build artifacts
if find . -maxdepth 4 \( -name CMakeCache.txt -o -name CMakeFiles \) -not -path './.agents/*' -not -path './tests/fixtures/*' | grep -q .; then
  echo "FAIL: in-source CMake artifacts found"; exit 1
else
  echo "PASS: no in-source CMake artifacts"
fi
```
