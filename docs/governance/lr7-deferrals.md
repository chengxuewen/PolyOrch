# LR7 Demand Records and Explicit Deferral Rulings

Date: 2026-12-22
Status: recorded in gate G2b (T2B-8/T2B-10) and Phase 2c local scope.

The user was asked for explicit rulings because no demand records existed for
T2B-8 (on-demand LuaRocks/Xrepo), T2B-10 (demand-backed release channels), and
the named CI runner parts of Phase 2c. The user selected:

1. **T2B-8 LuaRocks/Xrepo:** "Explicitly defer T2B-8 (recommended)" — no real rockspec or
   Xrepo demand record is provided; no `luarocks` or Xrepo adapter surface is
   added in Phase 2b. Future work requires a new demand record (requester/use
   case, target repository or rockspec link, owner, rollback) before an adapter
   can be proposed.
2. **T2B-10 demand-backed release channels:** "Explicitly defer T2B-10 (recommended)" — no
   channel demand record is provided (requester/use case, target package/repo
   link, owner, credential owner/custodian, secret-store reference, rollback).
   No release channel or credential/secret-store configuration is added; the
   existing release workflow/attestation surface is unchanged.
3. **Phase 2c named platform CI runners:** "Defer the platform runner part first (recommended)" — no
   named runner ownership/cost approval exists for Linux arm64, macOS, or
   Windows x64. Those runner/workspace/platform evidence tasks are deferred;
   only locally verifiable platform prerequisite/ELF validation and the
   read-only IDE thin CLI/JSON adapter work are implemented. No platform
   support claim is made beyond local Linux x64 verification.

These deferral records contain no secret values. Rollback is not applicable
because no adapter, channel, credential, or release workflow change was made
for the deferred items.
