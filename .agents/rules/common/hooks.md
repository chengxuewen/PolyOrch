# Hooks

## Hook types (host lifecycle)

- **PreToolUse** -- before tool execution (validation, parameter modification)
- **PostToolUse** -- after tool execution (auto-format, checks)
- **Stop** -- when session ends (final verification)

## Auto-accept permissions

Use with caution: enable for trusted, well-defined plans; disable for exploratory work. Never use a
dangerously-skip-permissions flag. Configure tool-permission rules in the host's own config
(`.opencode/opencode.json`).

## TodoWrite best practices

Use a todo list to track multi-step tasks, verify understanding, enable real-time steering, and show
granular steps. A good list reveals out-of-order steps, missing items, extra unnecessary items, wrong
granularity, or a misread requirement.

## Git hooks (this repo)

- `scripts/agents/agents-cli.py` orchestrates AgentsKit (`tools/AgentsKit`) for generated
  MCP/role layers and PolyOrch hubs; `check --staged` validates the staged snapshot.
- `scripts/hooks/pre-commit` -- runs `agents-cli.py check --staged` against the staged index
  (read-only: never rewrites the worktree); never `--no-verify` a config change.
- `scripts/hooks/commit-msg` -- enforces the commit shape (C9).
- Install with `scripts/install-hooks.sh` (copies into `.git/hooks`; never `hooksPath`).

## Executable checks

```bash
python3 -m json.tool .opencode/opencode.json > /dev/null && echo "config valid"
```