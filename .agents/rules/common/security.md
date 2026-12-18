# Security Guidelines

## Mandatory Security Checks

Before ANY commit:
- [ ] No hardcoded secrets (API keys, passwords, tokens)
- [ ] All user inputs validated
- [ ] SQL injection prevention (parameterized queries)
- [ ] XSS prevention (sanitized HTML)
- [ ] CSRF protection enabled
- [ ] Authentication/authorization verified
- [ ] Rate limiting on all endpoints
- [ ] Error messages don't leak sensitive data

## Secret Management

- NEVER hardcode secrets in source code
- ALWAYS use environment variables or a secret manager
- Validate that required secrets are present at startup
- Rotate any secrets that may have been exposed

## Security Response Protocol

If security issue found:
1. STOP immediately
2. Use the **security-hardening** skill + **code-reviewer** / **evidence-critic** roles
3. Fix CRITICAL issues before continuing
4. Rotate any exposed secrets
5. Review entire codebase for similar issues

## Runnable Check

```bash
# Verify: no plaintext secret literals in tracked code/config surfaces
# (fixtures/docs/rules examples are excluded; they intentionally show patterns)
if git grep -nE '(^|[^A-Za-z])(sk-[A-Za-z0-9]{20,}|api[_-]?key[[:space:]]*=|password[[:space:]]*=)' -- scripts cmake tests examples .github .opencode ':!tests/fixtures/**' ':!*.lock'; then
  echo "FAIL: suspected secret literal"; exit 1
else
  echo "PASS: no suspected secret literals"
fi
# Verify: no vendor/toolchain directory accidentally staged
if git ls-files --error-unmatch .agents/.pixi scripts/agents/.npm-prefix 2>/dev/null; then
  echo "FAIL: ignored toolchain artifacts are tracked"; exit 1
else
  echo "PASS: toolchain artifacts remain ignored"
fi
```
