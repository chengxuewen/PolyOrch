---
name: parallel-subagent-delivery
description: "Dispatch a multi-task plan to subagents: one fresh implementer per task, a spec-and-quality review after each, a bounded fix loop, parallel dispatch only across independent surfaces. Use when executing a ruled plan task by task."
---

# parallel-subagent-delivery — Task by Task, Reviewed Each Step

> One fresh implementer per task; review after each; parallel only where surfaces are independent.

## Protocol

1. Slice the plan into self-contained tasks (each leaves the workspace green).
2. Dispatch one **fresh** implementer per task with full context (no "as mentioned before").
3. After each: a spec-and-quality review (the task met its acceptance + the gate is green).
4. Bounded fix loop: at most 2 rounds; a third failure means the task slice is defective -- re-slice.
5. Parallel dispatch only across tasks with no shared edit surface.

## Anti-patterns

- One mega-agent doing everything (no independent review point).
- Parallel edits to the same files (merge conflicts, drift).

## Hand-off

- Slicing one implementation -> `incremental-implementation`.
- Reviewing a dispatch -> `expert-panel-review`.