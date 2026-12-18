# Code Review Standards

## Purpose

Code review ensures quality, security, and maintainability before code is merged. This rule defines when and how to conduct code reviews.

## When to Review

**MANDATORY review triggers:**

- After writing or modifying code
- Before any commit to shared branches
- When security-sensitive code is changed (auth, payments, user data)
- When architectural changes are made
- Before merging pull requests

**Pre-Review Requirements:**

Before requesting review, ensure:

- All automated checks (CI/CD) are passing
- Merge conflicts are resolved
- Branch is up to date with target branch

## Review Checklist

Before marking code complete:

- [ ] Code is readable and well-named
- [ ] Functions &lt;50 lines: verify with `wc -L` on changed files
- [ ] Files &lt;800 lines: verify with `wc -l` on changed files (documented deliberate exceptions like `cmake/PolyOrchPixiHelpers.cmake` excepted)
- [ ] No deep nesting (&gt;4 levels): check indent depth in diff
- [ ] Errors handled explicitly: CMake `FATAL_ERROR`/status contract and shell exit codes honored; no silent failures
- [ ] No hardcoded secrets: use the check in `.agents/rules/common/security.md` or `security-hardening`
- [ ] No debug leftovers: review the diff for stray `message(STATUS ...)` / `console.log` / `dbg!`
- [ ] Regression coverage exists: affected `tests/cases/t-*.cmake` case runs and `bash tests/run.sh` is green
- [ ] Gate chain confirmed: `bash scripts/check.sh --strict` (and `bash scripts/gate.sh` for product changes)

## Security Review Triggers

**STOP and use the `security-hardening` skill + `code-reviewer`/`evidence-critic` roles when:**

- Authentication or authorization code
- User input handling
- Database queries
- File system operations
- External API calls
- Cryptographic operations
- Payment or financial code

## Review Severity Levels

| Level | Meaning | Action |
|-------|---------|--------|
| CRITICAL | Security vulnerability or data loss risk | **BLOCK** - Must fix before merge |
| HIGH | Bug or significant quality issue | **WARN** - Should fix before merge |
| MEDIUM | Maintainability concern | **INFO** - Consider fixing |
| LOW | Style or minor suggestion | **NOTE** - Optional |

## Agent Usage

Use these agents for code review:

| Role / skill | Purpose |
|-------|---------|
| **code-reviewer** (`.agents/agents/code-reviewer.md`) | General code quality, patterns, best practices (five-axis verdict) |
| **evidence-critic** (`.agents/agents/evidence-critic.md`) | Evidence and claim challenge |
| **security-hardening** skill | Security vulnerabilities, OWASP Top 10, secret scanning |
| **cmake-surface** / **build-ci** roles | Surface-specific review mounts when applicable |

## Review Workflow

```
1. Run git diff to understand changes
2. Check security checklist first
3. Review code quality checklist
4. Run relevant tests (`bash tests/run.sh`, affected `tests/cases/t-*.cmake`)
5. Confirm the governance gate (`bash scripts/check.sh --strict`)
6. Use the appropriate role/skill for detailed review
```

## Common Issues to Catch

### Security

- Hardcoded credentials (API keys, passwords, tokens)
- SQL injection (string concatenation in queries)
- XSS vulnerabilities (unescaped user input)
- Path traversal (unsanitized file paths)
- CSRF protection missing
- Authentication bypasses

### Code Quality

- Large functions (>50 lines) - split into smaller
- Large files (>800 lines) - extract modules
- Deep nesting (>4 levels) - use early returns
- Missing error handling - handle explicitly
- Mutation patterns - prefer immutable operations
- Missing tests - add test coverage

### Performance

- N+1 queries - use JOINs or batching
- Missing pagination - add LIMIT to queries
- Unbounded queries - add constraints
- Missing caching - cache expensive operations

## Approval Criteria

- **Approve**: No CRITICAL or HIGH issues
- **Warning**: Only HIGH issues (merge with caution)
- **Block**: CRITICAL issues found

## Integration with Other Rules

This rule works with:

- [testing.md](testing.md) - Test coverage requirements
- [security.md](security.md) - Security checklist
- [development-workflow.md](development-workflow.md) - Workflow and commit shape (C9)
- [agents.md](agents.md) - Agent delegation
