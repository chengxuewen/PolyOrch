# Tool Routing -- exploration tool division of labor

> Target audience: AI agents searching/exploring this repository.
> This file defines boundaries, not priorities -- the host's own search commands are not overridden.

## Division matrix

| Query type | Tool | Why |
|---|---|---|
| Exact text / known symbol / exact citation | Native Grep or LSP (`findReferences` / `goToDefinition`) | Fastest, explainable |
| Call paths / impact surface / pre-edit blast radius | LSP via `local-serena` MCP or host LSP (clangd for C/C++, rust-analyzer, bash-language-server, CMake language server) | Type-system-backed; resolves what a text index cannot |
| In-repo structure overview / unfamiliar area | `codegraph_explore` via `local-codegraph` MCP | One call returns related symbols and call paths; confirm ambiguous names with LSP/Grep |
| Browser-facing verification / runtime page behavior | `local-playwright` MCP | Only face that sees the running page; procedure owned by `browser-testing` |
| Fuzzy zone solvable by either | Pick one path and finish it | Running two retrieval paths for the same question wastes tokens |

## Usage constraints

- Source code returned by any MCP tool counts as Read; do not re-read the same file.
- When an index is missing or a path is not indexed, fall back to built-in tools -- do not retry it blindly.
- LSP not injected? `local-serena` provides the same semantics; if neither is present, Grep/LSP-native is the fallback.
- A server not injected at all degrades to the native-tool path -- that is a working configuration, not a failure.

## Lock-in convention

`local-codegraph`, `local-serena`, and `local-playwright` are locked to their matrix rows above:
`scripts/agents/gate-mcp.py` enforces that every server in `.agents/mcp.json` is named here, every
server named here exists in `.agents/mcp.json`, and this file is mounted in
`.opencode/opencode.json` `instructions[]`.
