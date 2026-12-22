# External Plugins and Third-Party Face

> Part of the [module reference](./00-overview.md). Target design and Phase 2a-1
> implementation for external adapter/provider plugins and third-party extension protocol
> (D56-D65); protocol version 1.0 is frozen in `tests/contract/protocol/tables.json` with
> four-face fixtures and core/CLI contract tests. Old-line CMake third-party dependency
> face (D50) retired with old CMake line.

## Plugin Configuration, Pinning, and Trust (D64 #12)

- `[plugins.<id>]` table in `polyorch.toml` with `kind = "adapter" | "environment" |
  "dependency" | "execution"`, explicit `command` argument array (no shell expansion, no
  implicit PATH lookup, no automatic download), optional `env`/`pass_env`/`secrets`
  allowlists (default clean launch environment; secrets redacted per D64 #10).
- No managed-store support for plugin binaries; users provide/install plugin binaries
  themselves. Lock/provenance record logical plugin identity (id, kind, self-reported
  name/version from initialize, protocol version, command digest) and local executable
  path/digest verification per portable-lock rules (D64 #1); `--locked`/`--frozen` verify
  local presence/digest, never download; release guard includes plugin executable tracking
  and cleanliness.
- Trust boundary: plugin is code execution boundary with user privileges (can read
  workspace/network; no host sandbox in v1, equal to project build scripts). Plugin-
  reported events/logs/artifacts/platform prerequisites/metadata are untrusted input:
  core validates payloads/locators against per-type allowlists, drops nested
  authoritative/output/exit/sequence fields, recomputes canonical workspace-confined
  artifact digests when a locator is present (`classification: core-computed`, plugin
  digests ignored; otherwise `plugin-reported` without digest), maps plugin diagnostic
  codes to `pluginCode` (never the core registry namespace), and stores internal
  plugin-reported records `{seq, requestId, source, event}` with per-client `seq`. Core
  alone owns authoritative NDJSON events (run-global seq/timestamps/task mapping) via
  its event sink when plugin task dispatch is wired in later phases; plugin cannot emit
  `runFinished`/final exit/registry codes; raw plugin error preserved in
  `error.data.pluginCode` with scalar validation/redaction.
- Plugin processes launched at workspace root; stderr drained to EOF and captured
  redacted (bounded 1 MiB); stdout must be protocol-only with bounded 16 MiB line
  reading; process tree killed on timeout/crash/cancel/EOF and on protocol/lifecycle
  failure; bounded event buffer (4096) and read queue (256) provide backpressure.

## JSON-RPC 2.0/stdio Protocol (frozen at G2a1/T2A1-1; D64 #12)

Transport: UTF-8 JSON-RPC 2.0 newline-delimited messages (no embedded raw newlines);
stdout protocol-only; stderr logs; **batch requests rejected**; **reverse requests
forbidden** in protocol v1 (plugins may send notifications only; core rejects reverse
request with MethodNotFound); default max line/message 16 MiB (configurable); per-request
timeout core-configured; bounded event/log queues/backpressure.

Lifecycle/versioning: `initialize` request `{clientInfo, supportedProtocolVersions,
capabilities}` -> result `{protocolVersion, serverInfo, capabilities:CapabilityCard}`;
version format fixed in protocol table (e.g. `MAJOR.MINOR`), negotiated/selected from
supported lists; mismatch returns fixed `UnsupportedProtocolVersion` error listing
supported versions and terminates; pre-initialize request => `NotInitialized` (except
`exit` notification), notifications dropped except exit; `initialized` notification; then
capability-gated methods. `shutdown` request returns null; only `exit` notification
accepted afterwards; exit code 0 if shutdown received else 1; EOF terminates; crashes/EOF
fail pending requests with stable diagnostics.

Error table: JSON-RPC standard codes (-32700/-32600/-32601/-32602/-32603) plus PolyOrch
application codes -32001..-32007 outside reserved -32768..-32000, in the implementation-defined server-error range -32000..-32099 (`RequestCancelled`,
`UnsupportedProtocolVersion`, `NotInitialized`, `CapabilityUnavailable`, `Timeout`,
`PluginCrashed`, `ProtocolViolation`, ...); `error.data` fixed
`{diagnostic?: {code,message,help?,detail?}, pluginCode?: number|string, retryable?: bool}`;
PolyOrch owns diagnostic codes from registry; plugin raw code preserved in pluginCode/
detail; secrets redacted from error text.

Methods (capability-gated):
- Common: `doctor`, `explain` (if implemented), `$/cancelRequest` notification (params
  `{id}` exact type match).
- BuildAdapter: `adapter/probe` (readonly/configure mode), `adapter/graph`,
  `adapter/plan`, `adapter/run` (verb build/test/pack/clean/run), `adapter/artifacts`;
  `adapter/clean` if separate (one normative table).
- EnvironmentProvider: `env/probe`, `env/resolve`, `env/lockIdentity`,
  `env/materializeLocked`, `env/verifyLocked`.
- DependencyProvider: `dep/probe`, `dep/resolve`, `dep/materialize`, `dep/lockIdentity`,
  `dep/explain`.
- ExecutionProvider: `exec/probe`, `exec/run` (typed command/env/cwd/mount/UID/network/
  platform params), `exec/cancel` if needed.

Events/logs: plugin sends `$/event` notifications `{requestId, event}` during a request;
event uses the task-level subset (taskStarted/taskLog/taskDiagnostic/taskArtifact/
taskFinished); core validates requestId correlation and per-type payload allowlists,
redacts secrets, drops authoritative/output/exit/sequence fields, recomputes artifact
digests from validated workspace-confined locators, maps plugin diagnostic codes to
`pluginCode`, and stores internal plugin-reported records with per-client `seq`
(authoritative NDJSON mapping belongs to the core event sink when plugin task dispatch
lands); plugin cannot emit runFinished/core lifecycle/release/PolyOrch registry codes;
no events after a request's response; events outside an active request or above the
4096 buffer limit are protocol violations; cancelled request stops further non-final
messages.

Cancellation: `$/cancelRequest` notification; cancelled request MUST still produce exactly
one response (RequestCancelled error or completed result if race; partial result allowed);
late/unknown id ignored; server stops work and kills its child process tree; core timeout
sends cancel then TERM grace→KILL.

## Freeze Gate Fixtures (T2A1-1)

Four fake external plugins (adapter/environment/dependency/execution) plus negative
tests (`tests/contract/protocol/cases.json`, `scripts/ci/check-protocol-fixtures.py`)
cover initialize/capability negotiation, read-only vs explicit configure probe,
resolve/lockIdentity/materializeLocked/verifyLocked, run with `$/event` notifications,
artifact reporting, cancel response/race/late/after-cancel messages, unsupported version,
pre-init request, unknown method/capability/invalid params, batch/reverse rejection,
malformed/invalid UTF-8/embedded newline/oversize line, timeout, crash/EOF,
shutdown/exit order/codes and post-shutdown rejection, error→diagnostic
mapping/pluginCode. Rust contract tests (`crates/polyorch-core/src/plugin.rs`,
`crates/polyorch-cli/tests/t2a1_plugins.rs`) cover clean-env ambient exclusion, PATH/
no-shell/no-download rejection, secret allowlist/missing-secret/error redaction, event
correlation/spoof stripping/forbidden event rejection, process-tree kill on
timeout/crash/cancel/EOF, plugin lock identity + local-state digest verification under
locked/frozen, release-guard executable tracking, and the plan/`--dry-run` plugin
boundary. The protocol open item is closed with this fixture evidence.

## Evidence and Sources

External facts (JSON-RPC 2.0, LSP/MCP/BSP patterns, vcpkg/Conan, plugin security) sourced
in [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md)
§11 (C2). Unimplemented ecosystem behavior remains TBD until its phase verifies primary
sources.

## Related Documents

- [`./01-contract.md`](./01-contract.md)
- [`./03-error-model.md`](./03-error-model.md)
- [`../architecture.md`](../architecture.md)
- [`../derived/adapters.md`](../derived/adapters.md)
- [`../plans/next-gen-orchestrator/DESIGN.md`](../plans/next-gen-orchestrator/DESIGN.md) §5-§6

## External Source Notes (C2)

- JSON-RPC 2.0 — https://www.jsonrpc.org/specification
- LSP base protocol/cancellation — https://microsoft.github.io/language-server-protocol/specifications/specification-current
- MCP stdio/versioning — https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/stdio, https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning
- BSP specification — https://build-server-protocol.github.io/docs/specification
- vcpkg/Conan integration — https://learn.microsoft.com/en-us/vcpkg/users/buildsystems/cmake-integration, https://docs.conan.io/2/integrations/cmake.html
