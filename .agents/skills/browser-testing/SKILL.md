---
name: browser-testing
description: "Browser-side verification workflow using Playwright MCP: boot the page, check console errors, capture a screenshot and a real interaction/heartbeat result. Use when a PolyOrch example ships a web-facing surface or a UI change needs evidence."
---

# Browser Testing

Use the enabled `local-playwright` MCP server (see `.agents/mcp.json` and
`scripts/agents/mcp_cli.py setup`) or an equivalent headless browser.

## Workflow

1. Build the page artifact from the same source as the native host; never hand-write a duplicate.
2. Open the page through Playwright MCP, navigate to the real entry URL, and hold the page open long
   enough for async boot to finish.
3. Capture console errors, failed network requests, and a real interaction/result (not just a
   non-empty DOM). A blank page or a static screenshot with no interaction is not a pass.
4. Record the page snapshot/screenshot and the observed result in the change evidence.
5. When the page surface is not part of the current checkout, report browser QA as unverified
   instead of claiming success.
