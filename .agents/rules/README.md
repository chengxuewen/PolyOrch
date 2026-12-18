# Rules

Rules are part of the `.agents/` directory, organized into a **common** layer plus **language-specific** directories:

```text
.agents/rules/
├── common/          # Language-agnostic principles (always install)
│   ├── agents.md
│   ├── code-review.md
│   ├── coding-style.md
│   ├── communication.md
│   ├── constraints.md
│   ├── development-workflow.md
│   ├── docker.md
│   ├── edit-safety.md
│   ├── hooks.md
│   ├── lesson-memory.md
│   ├── patterns.md
│   ├── performance.md
│   ├── security.md
│   ├── testing.md
│   └── tool-routing.md
├── on-demand/       # Loaded only when the task needs them
│   └── edit-safety-details.md
├── cpp/             # C/C++ specific
├── csharp/          # C# specific
├── dart/            # Dart specific
├── golang/          # Go specific
├── java/            # Java specific
├── kotlin/          # Kotlin specific
├── perl/            # Perl specific
├── php/             # PHP specific
├── python/          # Python specific
├── rust/            # Rust specific
├── swift/           # Swift specific
├── typescript/      # TypeScript/JavaScript specific
└── web/             # Web and frontend specific
```

- **common/** contains universal principles — no language-specific code examples.
- **Language directories** extend the common rules with framework-specific patterns, tools, and code examples. Each file references its common counterpart.

Rules are project-local and read directly by the AI assistant from `.agents/rules/` — no copying to `~/.claude/` needed.

## Rules vs Skills

- **Rules** define standards, conventions, and checklists that apply broadly (e.g., "80% test coverage", "no hardcoded secrets").
- **Skills** (`skills/` directory) provide deep, actionable reference material for specific tasks (e.g., `python-patterns`, `golang-testing`).

Language-specific rule files reference relevant skills where appropriate. Rules tell you *what* to do; skills tell you *how* to do it.

## Adding a New Language

To add support for a new language (e.g., `rust/`):

1. Create an `.agents/rules/rust/` directory
2. Add files that extend the common rules:
   - `coding-style.md` — formatting tools, idioms, error handling patterns
   - `testing.md` — test framework, coverage tools, test organization
   - `patterns.md` — language-specific design patterns
   - `hooks.md` — PostToolUse hooks for formatters, linters, type checkers
   - `security.md` — secret management, security scanning tools
3. Each file should start with:
   ```
   > This file extends [common/xxx.md](../common/xxx.md) with <Language> specific content.
   ```
4. Reference existing skills if available, or create new ones under `skills/`.

For non-language domains like `web/`, follow the same layered pattern when there is enough reusable domain-specific guidance to justify a standalone ruleset.

## Rule Priority

When language-specific rules and common rules conflict, **language-specific rules take precedence** (specific overrides general). This follows the standard layered configuration pattern (similar to CSS specificity or `.gitignore` precedence).

- `.agents/rules/common/` defines universal defaults applicable to all projects.
- `.agents/rules/golang/`, `.agents/rules/python/`, `.agents/rules/swift/`, `.agents/rules/php/`, `.agents/rules/typescript/`, etc. override those defaults where language idioms differ.

### Example

`common/coding-style.md` recommends immutability as a default principle. A language-specific `golang/coding-style.md` can override this:

> Idiomatic Go uses pointer receivers for struct mutation — see [common/coding-style.md](../common/coding-style.md) for the general principle, but Go-idiomatic mutation is preferred here.

### Common rules with override notes

Rules in `.agents/rules/common/` that may be overridden by language-specific files are marked with:

> **Language note**: This rule may be overridden by language-specific rules for languages where this pattern is not idiomatic.
