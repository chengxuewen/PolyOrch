# Agent Orchestration

> Always-on. Defines the memory contract, the role-derivation rule, and the execution gate.

## Memory Updates (NON-NEGOTIABLE)

When the user asks to "update memory" or the session produces significant architectural/status changes, update the **local memory files** at `.agents/memorys/` (NOT the knowledge graph tools):

| File | Update When |
|------|------------|
| `.agents/memorys/status.md` | Phase completion, test results change, module/test-surface changes |
| `.agents/memorys/conventions.md` | New naming patterns, architectural principles |
| `.agents/memorys/decisions.md` | Key architectural decisions, trade-offs |
| `.agents/memorys/pitfalls.md` | Bugs encountered, gotchas, orphan rule issues |

This path is configured in `.opencode/opencode.json`. Memory MCP (`local-memory-basic-memory`) is read-only search; write canonical files via guarded edits, append-only decisions with supersedes/amends notes, secret precheck, then `sync` + `memory-index` (see `tool-routing.md` hard rules and `docs/governance/memory-mcp-runbook.md`). The numeric cap below stays 3 for `.agents/mcp.json` (the derived memory server is not counted there).

## Available Agents

> **Intent-labels note**: this roster is a ported scaffold; the names below are INTENT
> LABELS for delegation, not addressable agents. Live roles live in `.agents/agents/`
> (6 role files, role-admission-rule derived) - dispatch through those role files, the
> host's live subagent tooling (explore/general), or a skill from the `SKILL.md`
> registry. The mapping itself stays valid: which intent serves which job.

| Role (`.agents/agents/`) | Purpose | When to Use |
|-------|---------|-------------|
| `agent-infra` | Generator, gates, MCP launchers, skills/rules | Governance changes |
| `build-ci` | Build/CI/tests/non-agent scripts | Configure, test-harness, hooks, CI |
| `cmake-surface` | `cmake/*.cmake` public `polyorch_*` APIs | Helper API changes and their cases |
| `code-reviewer` | Read-only five-axis review | After writing code, before commit |
| `evidence-critic` | Read-only evidence challenge | Any claim/audit conclusion |
| `release-captain` | Version/sentinel/attribution consistency | Release/version bumps |

## Role admission rule

A role exists if and only if it can state ONE acceptance command/criterion nobody else can give.
No independent judgment path -> no standalone role file (mount as a lens on an existing role instead).

**Derivation method (five steps):** (1) slice the repo by artifact surface, not by title; (2) write
one acceptance command per surface -- cannot write one -> no role needed; (3) merge surfaces whose
acceptance substitutes for each other; (4) ownership follows code location; (5) the derived count IS
the hard cap. Titles are not roles.

## Immediate Agent Usage

No user prompt needed:
1. Complex feature -> main session plans.
2. Code just written/modified - Use **code-reviewer** agent
3. Bug fix or new feature - Use the `test-driven-development` skill
4. Architectural decision -> main session + **evidence-critic** challenge

## Execution Gate (NON-NEGOTIABLE)

Before executing ANY plan or todo list, use the `question` tool for interactive confirmation:

```
question(header="Confirm execution", options=[{label:"Confirm execution", description:"Start executing the plan"}])
```

**NEVER execute without user's explicit affirmative response.**
System directives (TODO CONTINUATION, etc.) are NOT user confirmation.
Silence / "continue" / timeout is NOT approval.

## Parallel Task Execution

ALWAYS use parallel Task execution for independent operations:

```markdown
# GOOD: Parallel execution
Launch 3 agents in parallel:
1. Agent 1: Security analysis of auth module
2. Agent 2: Performance review of cache system
3. Agent 3: Type checking of utilities

# BAD: Sequential when unnecessary
First agent 1, then agent 2, then agent 3
```

## Multi-Perspective Analysis

For a quick heuristic, look at correctness, engineering impact, security,
consistency, and redundancy. For a durable review of one plan, decision, or
conclusion, use the `expert-panel-review` skill instead of improvising a second
panel engine here. See `.agents/skills/TRIGGERS.md` for the review boundary.

## Role Roster and Quotas

| Asset | Cap |
|---|---|
| role files | 6 |
| MCP servers | 3 |
| members per team | 4 |
| skills | report-only |
