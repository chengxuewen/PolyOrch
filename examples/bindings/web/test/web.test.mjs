import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { abiVersion as bindingAbiVersion, score as bindingScore } from "../../bindings/node/src/index.mjs";
import { createAppServer, startServer } from "../server.mjs";

const testDir = path.dirname(fileURLToPath(import.meta.url));
const webDir = path.resolve(testDir, "..");

async function withServer(fn, options = {}) {
  const running = await startServer({ host: "127.0.0.1", port: 0, ...options });
  try {
    return await fn(running, `http://127.0.0.1:${running.port}`);
  } finally {
    await running.close();
  }
}

async function postScore(base, body, headers = { "Content-Type": "application/json" }) {
  return fetch(`${base}/api/score`, {
    method: "POST",
    headers,
    body: typeof body === "string" ? body : JSON.stringify(body),
  });
}

await withServer(async (running, base) => {
  const root = await fetch(`${base}/`);
  assert.equal(root.status, 200);
  assert.match(root.headers.get("content-type") ?? "", /text\/html/);
  assert.equal(root.headers.get("x-content-type-options"), "nosniff");
  assert.match(root.headers.get("content-security-policy") ?? "", /default-src 'self'/);
  assert.match(await root.text(), /id="score-form"/);

  const favicon = await fetch(`${base}/favicon.ico`);
  assert.equal(favicon.status, 204);

  const css = await fetch(`${base}/app.css`);
  assert.equal(css.status, 200);
  assert.match(css.headers.get("content-type") ?? "", /text\/css/);

  const js = await fetch(`${base}/app.js`);
  assert.equal(js.status, 200);
  assert.match(js.headers.get("content-type") ?? "", /javascript/);
  assert.match(await js.text(), /mountApp/);

  const health = await fetch(`${base}/api/health`);
  assert.equal(health.status, 200);
  assert.deepEqual(await health.json(), { status: "ok", abiVersion: 1 });

  const healthPost = await fetch(`${base}/api/health`, { method: "POST" });
  assert.equal(healthPost.status, 405);

  assert.equal((await fetch(`${base}/`)).status, 200);
  const rootPost = await fetch(`${base}/`, { method: "POST" });
  assert.equal(rootPost.status, 405);
  const scoreGet = await fetch(`${base}/api/score`);
  assert.equal(scoreGet.status, 405);
  assert.equal((await fetch(`${base}/missing`)).status, 404);
  assert.equal((await fetch(`${base}/..%2Fserver.mjs`)).status, 404);

  const cases = [
    { label: "polyglot", raw: 150, expected: bindingScore("polyglot", 150) },
    { label: "polyglot", raw: -5, expected: bindingScore("polyglot", -5) },
    { label: "", raw: -5, expected: bindingScore("", -5) },
    { label: null, raw: -5, expected: bindingScore(null, -5) },
    { label: "café", raw: 150, expected: bindingScore("café", 150) },
  ];
  for (const item of cases) {
    const response = await postScore(base, { label: item.label, raw: item.raw });
    assert.equal(response.status, 200, JSON.stringify(item));
    const payload = await response.json();
    assert.equal(payload.score, item.expected);
    assert.equal(payload.abiVersion, bindingAbiVersion());
    assert.equal(payload.abiVersion, 1);
  }
  assert.equal(bindingAbiVersion(), running.binding.abiVersion());

  assert.equal((await postScore(base, "{bad json")).status, 400);
  assert.equal((await postScore(base, { label: 42, raw: 1 })).status, 400);
  assert.equal((await postScore(base, { label: "x", raw: 1.5 })).status, 400);
  assert.equal((await postScore(base, { label: "x", raw: 2147483648 })).status, 400);
  assert.equal((await postScore(base, { label: "bad\0label", raw: 0 })).status, 400);
  assert.equal(
    (await postScore(base, JSON.stringify({ label: "x".repeat(5000), raw: 1 }))).status,
    413,
  );
  const wrongType = await fetch(`${base}/api/score`, {
    method: "POST",
    headers: { "Content-Type": "text/plain" },
    body: '{"label":"x","raw":1}',
  });
  assert.equal(wrongType.status, 415);
});

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "polyglot-web-"));
try {
  const addressFile = path.join(tmp, "server-address.json");
  await withServer(async (running) => {
    const info = JSON.parse(fs.readFileSync(addressFile, "utf8"));
    assert.equal(info.host, "127.0.0.1");
    assert.equal(info.port, running.port);
    assert.equal(info.pid, process.pid);
  }, { addressFile });
  assert.equal(fs.existsSync(addressFile), false);
} finally {
  fs.rmSync(tmp, { recursive: true, force: true });
}

const fakeServer = createAppServer({
  binding: { abiVersion: () => 7, score: (label, raw) => (label === "x" ? raw : 0) },
  publicDir: path.join(webDir, "public"),
});
await new Promise((resolve) => fakeServer.listen(0, "127.0.0.1", resolve));
try {
  const address = fakeServer.address();
  const base = `http://127.0.0.1:${address.port}`;
  const health = await (await fetch(`${base}/api/health`)).json();
  assert.equal(health.abiVersion, 7);
  const score = await (await postScore(base, { label: "x", raw: 42 })).json();
  assert.deepEqual(score, { score: 42, abiVersion: 7 });
} finally {
  await new Promise((resolve) => fakeServer.close(resolve));
}

console.log("web_ui test: ok");
