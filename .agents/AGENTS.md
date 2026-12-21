# .agents — Agent Governance Tree

Parent: `/AGENTS.md` (project facts and the generated skill/memory regions). This file covers only
the governance subsystem.

## OVERVIEW

Single source for memory, rules, skills, MCP registry, host target declarations and generated
hubs. Edit `.agents/`; never hand-edit a generated layer.

## STRUCTURE

```text
.agents/
├── AGENTS.md                   # this governance hub
├── targets.json                # host targets (AgentsKit schema 3)
├── mcp.json                    # canonical local MCP selection (schema 2)
├── mcp.local.json.example      # local-only overlay template (mcp.local.json gitignored)
├── pixi.toml / pixi.lock       # governance toolchain env (serena; explicit --manifest-path)
├── agents/*.md                 # role sources (6) -> generated .opencode/agents/*.md
├── teams/*.md                  # orchestration-intent teams (3, YAML frontmatter)
├── templates/                  # generated hub templates
├── memorys/                    # status/conventions/decisions(+chunks)/pitfalls/backlog/history-archive
├── rules/common, rules/on-demand, rules/<language>/  # mounted core + on-demand + language packs
└── skills/<name>/SKILL.md + TRIGGERS.md              # curated skills + trigger ownership
```

## WHERE TO LOOK

| Task | Location |
|---|---|
| Current status / phase | `.agents/memorys/status.md` (<8,000 B, loaded every turn) |
| Conventions + executable checks | `.agents/memorys/conventions.md` |
| Architecture decisions | `.agents/memorys/decisions.md` + `decisions/INDEX.md` |
| Pitfalls | `.agents/memorys/pitfalls.md` |
| Agent-system backlog | `.agents/memorys/backlog.md` |
| Pre-action research protocol | `.agents/skills/think-before-act/SKILL.md` |
| Tool routing (grep vs LSP vs codegraph) | `.agents/rules/common/tool-routing.md` |
| Generated hubs / sync | `python3 scripts/agents/agents-cli.py check|sync` |
| Daily front door / CLIs | `./polyorch.sh` (`agents`, `mcp`, `check`, `ci`, `gate`, `version`, `init`) |

## CONVENTIONS (this subtree)

- `instructions[]` files load every turn; keep total <= 64 KiB via `scripts/gate-context-budget.sh`.
- Never hand-edit generated layers (`AGENTS.md` regions, `CONSTRAINTS.md`, `SKILL.md`, `.mcp.json`,
  `.opencode/opencode.json` `mcp{}`, `.opencode/agents/*.md`); edit `.agents/` then run `agents-cli.py sync` (C7).
- Memory IDs `C{n}` / `D{n}` / `PIT-{n}` are local; donor ids are historical references only.
- Functional CJK trigger phrases are allowed only with the C4 marker/quote allowance enforced by
  `scripts/gate-i18n.sh`.
- `.refinfo/**` is read-only donor reference; never edit or `git add` it.
- `.agents/mcp.local.json` is local-only and gitignored; it never affects generated output.
- AgentsKit schema 3/2 is canonical; `agents-cli.py` delegates generated MCP/role layers to
  `tools/AgentsKit` and owns PolyOrch hubs/checks.
