---
name: agent-infrastructure
description: "Agent-infrastructure orchestration team for generator, gate and governance changes. Use for .agents/ and scripts/agents/ changes."
mode: primary
lead: agent-infra
members: [agent-infra, code-reviewer, evidence-critic]
skills: [test-driven-development, code-review-and-quality, think-before-act]
---
# Agent-infrastructure team (orchestration intent, host-neutral)

A team is an orchestration intent, not a host file format. The main session is the lead.

## Members
- `agent-infra`
- `code-reviewer`
- `evidence-critic`

## Product
`agents-cli.py sync` / `check` green plus negative-case evidence.

## Flow
1. `agent-infra` makes the generator/gate change.
2. `agent-infra` proves idempotence and a planted drift red.
3. `code-reviewer` gives the five-axis verdict; `evidence-critic` challenges claims.
4. The maintainer merges; the lead does not self-approve.
