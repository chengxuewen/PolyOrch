# G2a1 Gate Review Record

Date: 2026-12-22
Range: `2fd1fb5^..fb6dca4` on branch `next` (Phase 2a-1 T2A1-1 / G2a1).

Round 1 fresh-context review found eight Blocking findings: plan query schema missing
the emitted `plugins` property; 16 MiB line reading/event queue unbounded; stderr
discarded with a 4096-line cutoff; process-tree cleanup on crash/EOF deferred to Drop
with a test that checked after Drop; shutdown ignored errors/timeouts/non-null/exit
status; error `pluginCode`/`retryable` leaked non-scalar/unredacted data; event/artifact
allowlists and recomputation/docs were inconsistent; and negative fixtures did not
exercise the Rust core (tautological/misleading tests). All were remediated in
`2a0f27f`: bounded `fill_buf` reader and bounded event/read queues; drained/captured/
redacted stderr; request/initialize/shutdown path-level process-tree kill with pre-Drop
assertion; full shutdown validation and tests; scalar error-data validation/redaction;
per-type event allowlists, core-assigned per-client seq, locator-confined artifact
digest recomputation; core framing/lifecycle/negative tests for all listed protocol
cases; plan query schema + fixture; executable/local-state/commandDigest mismatch
tests.

Round 2 re-review verified B1-B6/B8 resolved and left residual B7: `taskDiagnostic`
nested fields not allowlisted, normalized artifact `digestSource` not in
`events.schema.json`, and docs claiming authoritative event-sink/global-seq mapping.
`4564714` rebuilt taskDiagnostic from an allowlist (mapping plugin code to
`pluginCode`, dropping nested spoof keys), removed `digestSource` and classified
recomputed locators `core-computed`, documented the internal per-client
`{seq, requestId, source, event}` plugin-reported wrapper versus the future core event
sink, and extended the stderr bound test above 1 MiB.

Round 3 re-review confirmed code items resolved; one residual docs-only contradiction
remained in `docs/derived/adapters.md`, `docs/architecture.md`, and
`docs/plans/next-gen-orchestrator/ARCHITECTURE.md`, plus two wording nits. `fb6dca4`
updated those passages, DESIGN §12.5 detail wording, and the tables typo. Round 4
confirmed no open Blocking finding across the range.

Review mode: read-only fresh-context subagent with targeted command verification.
