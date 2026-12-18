# PolyOrch Skills Registry

> Single source: `.agents/skills/<name>/SKILL.md`. Trigger ownership: `.agents/skills/TRIGGERS.md`.
> Mounted natively via `.opencode/opencode.json` `skills`. Generated from
> `.agents/templates/SKILL.md` + `.agents/skills/*/SKILL.md`; never hand-edit (C7).

## Layer 1 — Plugin skills (not versioned with this repository)

Loaded by the plugins declared in `.opencode/opencode.json` → `plugin`:
`ponytail` (over-engineering review / lazy-solution discipline) and `context-mode`
(sandboxed context processing and an indexed knowledge base).

## Layer 2 — Project skills (`.agents/skills/`, versioned with this repository)

<!-- BEGIN:skill-registry -->
<!-- END:skill-registry -->

## Division of labour

Rules are permanent constraints; skills are on-demand deep workflows; memory records durable
facts and decisions. Trigger boundaries and one-owner ownership live in
`.agents/skills/TRIGGERS.md`.

### Vendored third party

The 58 Xmake agent skills (Apache-2.0) are retained outside the skill loader under
`docs/reference/xmake-skills/` as reference corpus (D31), verified by C5.
