# Code Edit Safety -- mounted core

> On-demand detail tables and historical cases live in
> [edit-safety-details.md](../on-demand/edit-safety-details.md). Read it before a bulk edit,
> generated-file repair, shell process cleanup, or long-session resume.

## Tool selection

| Change size | Tool | Rule |
|---|---|---|
| Rewrite entire function/file | `write` | Guarantees brace balance, no stale lines |
| <=20 line single-location edit | `edit` | Minimal diff, safe for small changes |
| Structural pattern replacement | `ast_grep_replace` | Syntax-aware, preserves matching |
| Complex multi-file refactor | Delegate or scripted Python replace | Isolated context, verify independently |

Never use `sed` for code modification; never resend a failed batch edit without a fresh read;
never hand-edit a file whose banner says generated.

## Core edit invariants

- **Verify immediately after every change.** Shell: `bash -n <script>`; Python: `python3 -m py_compile <file>`;
  Rust examples: `cargo check -p <crate>` (when available); CMake: run the affected `tests/cases/` case;
  JSON: `python3 -m json.tool <file>`. On failure STOP, re-read, restore.
- **Brace safety:** every delimiter matches; no duplicate definitions or closing braces.
- **Batch/range replace:** verify both new and old sides after removal (`grep -c` old == 0, new >= 1).
- **Multi-line replace:** after editing `.py`/`.rs`, `grep -c "<pattern>" <file>` must be 1.
- **Python batch replace:** assert each block up front or write per block; never write once at the end.
- **Large markdown appends:** use `cat >> file <<'EOF'` heredoc, not edit-tool JSON.
- **Formatting:** never run workspace-wide `cargo fmt`; format only the touched Rust file.
- **Generated files:** if a file says generated/do not edit, fix the emitter, regenerate, verify.
- **Git recovery:** recover staged deletions with `git checkout HEAD -- <paths>`; never `git reset --hard`
  over unrelated uncommitted work; check index and worktree counts after bulk recovery.

## Non-negotiable gates and honesty

- Ask the user before protocol/data-flow/transport/API-contract architecture changes.
- Present the plan and get explicit affirmative approval before editing/executing; silence is not approval.
- Always run the tests you claim; report actual output; never call partial tests end-to-end proof.
- When Playwright/browser MCP is registered, verify browser features yourself and report console output;
  otherwise state browser QA is unverified.
- Do not ask the user to test what you can test yourself.

## Shell safety

- Never `pgrep -f`/`pkill -f` a pattern matching your own command line; use `pgrep -x <name>` or PID.
- In `set -euo pipefail` cleanup, suffix `pkill`/`pgrep` with `|| true`; wrap long commands with
  `timeout -k 5 <sec>`.
- Killing and relaunching: launch with `setsid nohup ... </dev/null & disown`, verify separately;
  check port with `ss -tlnp`.
- Run repository gates verbatim from `.agents/memorys/conventions.md`; never a remembered variant.

## Verification scope

- Match verification scope to change scope: docs/memory-only changes run affected convention blocks;
  code/phase changes run the full gate chain.
- Redirect test/build output to a file before counting; do not parse totals through a live tty.
- Read the leg capture before calling a red a flake; rerun warm twice; never edit/disable a timing
  test on one cold red.
