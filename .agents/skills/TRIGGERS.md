# Skill Trigger Matrix

> Boundary map, not a skill. A phrase has exactly ONE owning skill.
> `scripts/agents/skills-links.py` machine-checks ownership.

| Intent | Trigger phrases | Owning skill | Hand-off / non-goal |
|---|---|---|---|
| Investigate before a non-trivial action | `think first`, `should we act`, `is it possible` | `think-before-act` | One-at-a-time ruling -> adjudication-walkthrough |
| Present decisions one at a time | `adjudicate`, `one at a time`, `walk the options` | `adjudication-walkthrough` | Multi-role review -> expert-panel-review |
| Three lenses on an option set | `community practice`, `long-term`, `most reasonable option` | `decision-lenses` | Rides adjudication-walkthrough |
| Explore before building something new | `brainstorm`, `design discussion`, `what do I want` | `brainstorming` | Implementation plan -> writing-plans |
| Write an implementation plan from a spec | `write a plan`, `implementation plan`, `task breakdown` | `writing-plans` | Execution -> executing-plans |
| Execute a plan inline, task by task | `execute the plan`, `inline execution`, `run the plan` | `executing-plans` | Parallel + review -> parallel-subagent-delivery |
| Execute a plan via subagents | `dispatch subagents`, `parallel delivery` | `parallel-subagent-delivery` | Slicing -> incremental-implementation |
| Write a failing test first | `write a test`, `red green`, `tdd` | `test-driven-development` | Rust tests -> rust-testing |
| Reproduce and fix a failure | `fix this`, `debug`, `it does not work` | `debugging-and-error-recovery` | Whether to act -> think-before-act |
| Review a diff or merge verdict | `review this`, `code review`, `merge verdict` | `code-review-and-quality` | Deep security -> security-hardening |
| Audit and harden security | `security audit`, `hardcoded secret`, `owasp` | `security-hardening` | Change verdict -> code-review-and-quality |
| Land a change in slices | `slice by slice`, `incremental`, `multi-file` | `incremental-implementation` | Test first -> test-driven-development |
| Design a contract before code | `api design`, `protocol message`, `cmake api` | `api-interface-design` | Retire old surface -> deprecation-and-migration |
| Record a decision / fix docs | `add a decision`, `record this`, `update docs` | `documentation-and-adrs` | Whole-corpus audit -> doc-audit |
| Bank session lessons | `lessons learned`, `session review` | `lesson-review` | One failure -> debugging-and-error-recovery |
| Route ambiguous intent to skills | `which skill`, `how to approach`, `what fits` | `skill-router` | Layer map -> repo-triage |
| Find the layer for a broad ask | `where is this`, `which layer`, `triage` | `repo-triage` | Which skill -> skill-router |
| Feed the right context to agents | `context budget`, `what to mount`, `polyglot` | `context-engineering` | Layer map -> repo-triage |
| Audit the whole repo | `repo audit`, `whole-repo audit`, `find drift` | `repo-audit` | Doc consistency -> doc-audit |
| Audit docs / architecture | `audit docs`, `document consistency` | `doc-audit` | Durable ADR -> documentation-and-adrs |
| Run a bounded multi-role review | `expert panel`, `multi-role review`, `red-team this plan` | `expert-panel-review` | Item rulings -> adjudication-walkthrough |
| Simplify hard-to-hold code | `simplify`, `reduce complexity`, `dead code` | `code-simplification` | Review result -> code-review-and-quality |
| Ground external usage in official docs | `official docs`, `which version`, `api usage` | `source-driven-development` | Contract design -> api-interface-design |
| Borrow before building | `reuse first`, `do we already have`, `before writing new` | `reuse-first` | Approval -> think-before-act |
| Release / tag / rollback | `release`, `tag`, `rollback` | `shipping-and-launch` | Pipeline -> build-ci role |
| Retire a public surface | `deprecate`, `migrate off`, `remove api` | `deprecation-and-migration` | New contract -> api-interface-design |
| Add logs / diagnostics | `observability`, `diagnostics`, `status message` | `observability-and-instrumentation` | One failure -> debugging-and-error-recovery |
| Compress a plan to a brief | `plan brief`, `one screen plan`, `condensed plan` | `plan-brief` | Audit plan -> doc-audit |
| Port a ruled external mechanism | `port mechanism`, `land the ruled pattern` | `mechanism-porting` | Discovery -> repo-audit |
| Author or retire a skill | `new skill`, `add skill`, `retire skill` | `skill-authoring` | Routing -> skill-router |
| Rust gates / unsafe / ABI baseline | `rust gates`, `clippy`, `msrv`, `c abi review` | `rust-engineering` | Idioms -> rust-patterns; tests -> rust-testing |
| Idiomatic Rust patterns | `rust pattern`, `ownership`, `error handling rust` | `rust-patterns` | Gates -> rust-engineering; tests -> rust-testing |
| Rust tests / coverage | `rust test`, `property test`, `coverage` | `rust-testing` | Diagnose -> debugging-and-error-recovery |
| Convert document/book into a skill | `book`, `extract skill from doc`, `book to skill` | `book-to-skill` | Authoring -> skill-authoring |
| Scan agent ecosystem / tune agents | `optimize agents`, `scan ecosystem`, `audit .agents` | `ecosystem-scan` | Repo audit -> repo-audit |
| Clean AI-generated noise | `ai slop`, `generated filler`, `noisy diff` | `ai-slop-cleanup` | Review -> code-review-and-quality |
| Keep gates honest / constraint-driven | `constraint`, `gate placement`, `anti-gaming` | `constraint-driven-development` | Gate implementation -> agent-infra role |
| Browser / Playwright verification | `browser test`, `playwright`, `console errors` | `browser-testing` | Debug -> debugging-and-error-recovery |
| CI pipeline changes / verification | `ci`, `pipeline`, `github actions`, `pre-merge` | `ci-cd-automation` | Release -> shipping-and-launch |
| Explore an OpenSpec change idea | `openspec explore`, `explore change` | `openspec-explore` | Proposal -> openspec-propose |
| Propose an OpenSpec change | `openspec propose`, `new change proposal` | `openspec-propose` | Implement -> openspec-apply-change |
| Implement an OpenSpec change | `openspec apply`, `implement change` | `openspec-apply-change` | Verify -> openspec-verify |
| Verify an OpenSpec change | `openspec verify`, `verify change` | `openspec-verify` | Archive -> openspec-archive-change |
| Archive a completed change | `openspec archive`, `archive change` | `openspec-archive-change` | Sync specs -> openspec-sync-specs |
| Sync delta specs to main specs | `openspec sync`, `sync specs` | `openspec-sync-specs` | No hand-off |
