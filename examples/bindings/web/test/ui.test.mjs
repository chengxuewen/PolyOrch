import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const testDir = path.dirname(fileURLToPath(import.meta.url));
const webDir = path.resolve(testDir, "..");
const workspaceRoot = path.resolve(webDir, "..");
const platform = process.platform === "linux" && process.arch === "x64" ? "linux-x64" : `${process.platform}-${process.arch}`;
const appPath = path.join(workspaceRoot, ".polyorch", "build", "web_ui", platform, "node", "static", "app.js");
const appSource = fs.readFileSync(appPath, "utf8");
assert.equal(appSource.includes("innerHTML"), false);
assert.equal(/\beval\s*\(/.test(appSource), false);
const syntax = spawnSync(process.execPath, ["--check", appPath], { cwd: webDir, encoding: "utf8" });
assert.equal(syntax.status, 0, syntax.stderr);

const app = await import(pathToFileURL(appPath).href);

function element(id, value = "") {
  return {
    id,
    value,
    textContent: "",
    listeners: new Map(),
    addEventListener(type, handler) {
      this.listeners.set(type, handler);
    },
    dispatch(type, event) {
      return this.listeners.get(type)?.(event);
    },
  };
}

const elements = new Map([
  ["score-form", element("score-form")],
  ["label", element("label", "polyglot")],
  ["raw", element("raw", "150")],
  ["status", element("status", "ready")],
  ["result", element("result", "")],
]);
const doc = {
  getElementById(id) {
    return elements.get(id) ?? null;
  },
};
const calls = [];
const fakeFetch = async (url, init) => {
  calls.push({ url, init, body: JSON.parse(init.body) });
  return {
    ok: true,
    status: 200,
    json: async () => ({ score: 2966450979, abiVersion: 1 }),
  };
};
const controller = app.mountApp(doc, fakeFetch);
await controller.submit();
assert.equal(calls.length, 1);
assert.equal(calls[0].url, "/api/score");
assert.deepEqual(calls[0].body, { label: "polyglot", raw: 150 });
assert.equal(elements.get("status").textContent, "ok");
assert.equal(elements.get("result").textContent, "score=2966450979 abi=1");

let prevented = false;
await elements.get("score-form").dispatch("submit", { preventDefault: () => { prevented = true; } });
await new Promise((resolve) => setTimeout(resolve, 0));
assert.equal(prevented, true);
assert.equal(calls.length, 2);

const callsBeforeInvalid = calls.length;
elements.get("raw").value = "1.5";
await controller.submit();
assert.equal(calls.length, callsBeforeInvalid);
assert.match(elements.get("status").textContent, /32-bit integer/);
assert.equal(elements.get("result").textContent, "");

elements.get("raw").value = "150";
const errorFetch = async () => ({
  ok: false,
  status: 400,
  json: async () => ({ error: "bad input" }),
});
const errorController = app.mountApp(doc, errorFetch);
await errorController.submit();
assert.equal(elements.get("status").textContent, "bad input");
assert.equal(elements.get("result").textContent, "");

console.log("web_ui ui test: ok");
