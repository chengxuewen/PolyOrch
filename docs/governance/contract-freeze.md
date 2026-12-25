# Contract Version and CLI Tables

> Generated from `tests/golden/contract-freeze.json` by `scripts/ci/check-diagnostics.py --write`. Do not hand-edit.

## Contract Versions

| Contract | Version |
|---|---|
| `configSchema` | `1` |
| `lockSchema` | `1` |
| `machineSchema` | `1` |
| `provenanceSchema` | `1` |
| `externalProtocol` | `1.0` |
| `cli` | `0.1.0` |
| `quickjs` | `2026-06-04` |

## Selectors

```text
target:<id>[#build|test|pack|clean|run] | task:<id> | artifact:<target>/<artifact-id> | <bare-id if unique>
```

## Commands

```text
execution: build | test | pack | run | clean | env install | init | fs-copy | fs-link | migrate | tool | deps install
leafFs: polyorch fs copy | polyorch fs link
query: graph | list | describe | plan | doctor | env-show | artifacts | explain | dependents | schema
```

## Flags

| Flag | Phase | Meaning |
|---|---|---|
| `--json` | v1 | single JSON query envelope / NDJSON events |
| `--locked` | v1 | assert portable lock; may materialize locked env |
| `--frozen` | v1 | locked + no PolyOrch network/download/install/lock-env writes |
| `--platform` | v1 | select one canonical platform slice |
| `--env` | v1 | override declared env binding for the invocation; unknown ids or env install positional conflict exit 2 |
| `--toolchain` | v1 | override defaults.toolchain and every deps.<id>.toolchain for the invocation; unknown ids exit 2 with POLYORCH_CONFIG_UNKNOWN_ENV_BINDING |
| `--manifest` | v1 | explicit polyorch.toml path |
| `--dry-run` | v1 | read-only plan alias |
| `--no-color` | v1 | disable ANSI color |
| `--verbose` | v1 | verbose human diagnostics/log paths |
| `--source` | v1 | dev override binary path (rejected locked/frozen) |
| `--jobs` | Phase 2 | parallel scheduler bounded worker count 1..=256 (default 1) |
| `--keep-going` | Phase 2 | continue independent tasks after failure; skip failed dependents |
| `--event-schema-version` | Phase 2 | event schema negotiation; rejected in v1 |
| `--diagnostics-format` | Phase 2 | additive SARIF diagnostics export written into the run directory; NDJSON remains canonical |
| `--test-report` | Phase 2 | additive JUnit XML task report written into the run directory; NDJSON remains canonical |

## Diagnostic Object

```json
{"code": "POLYORCH_CONFIG_UNKNOWN_KEY", "detail": {}, "help": "optional remediation", "message": "human-editable message", "related": ["optional related ids"], "severity": "error", "target": "optional target id", "task": "optional task id"}
```

## Query Object Golden

```json
{"command": "list", "data": {"targets": ["host"], "tasks": ["gen_bindings"]}, "diagnostics": [], "schemaVersion": 1}
```

## Event Object Golden

```json
{"schemaVersion": 1, "seq": 1, "stream": "stdout", "taskId": "host", "text": "redacted output", "timestamp": "2026-12-21T00:00:00Z", "type": "taskLog"}
```

