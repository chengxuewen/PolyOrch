# Common Patterns

## Skeleton projects

When implementing new functionality, search for battle-tested skeletons first, then evaluate
candidates in parallel across four axes: security assessment, extensibility analysis, relevance
scoring, implementation planning. Adopt the best match, iterate within its structure.

## Design patterns

- **Repository pattern** -- encapsulate data access behind a consistent interface with the standard
  operations (findAll, findById, create, update, delete); concrete implementations handle the storage
  (database, API, file), business logic depends on the abstract interface, and mock-based testing
  becomes trivial.
- **API response envelope** -- consistent shape: a success/status indicator, a data payload
  (nullable on error), an error message (nullable on success), and pagination metadata
  (total, page, limit).

## Rust idioms (see rust/patterns.md for depth)

- Errors: `thiserror` for libraries, `anyhow` for applications.
- Borrow over clone; `&str` over `String`, `&[T]` over `Vec<T>` at call boundaries.

## Executable checks

```bash
# Verify: no oversized governance/helper script (CMake modules may carry documented exceptions)
find scripts/agents -type f \( -name '*.py' -o -name '*.sh' \) -exec wc -l {} + 2>/dev/null | awk '$1>800{print}'
```