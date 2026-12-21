---
name: delivery-review
description: "Independent five-axis delivery review team. Use after code changes to produce a verdict with per-finding evidence."
mode: primary
lead: code-reviewer
members: [code-reviewer, evidence-critic]
skills: [code-review-and-quality, think-before-act]
---
# Delivery-review team (orchestration intent, host-neutral)

A team is an orchestration intent, not a host file format. The main session is the lead.

## Members
- `code-reviewer`
- `evidence-critic`

## Scenario mounts
Pick from existing roles per change: `cmake-surface` (helper API), `build-ci` (tests/CI),
`release-captain` (version/release), `agent-infra` (governance).

## Product
A five-axis verdict on the change plus per-finding evidence, with the gate chain confirmed green.

## Flow
1. Announce the lineup and mounts.
2. Each member forms an independent conclusion first.
3. Keep disagreements on the record.
4. The lead merges the verdict; the lead does not review its own change.
