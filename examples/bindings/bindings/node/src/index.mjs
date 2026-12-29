import fs from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const packageDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const workspaceRoot = path.resolve(packageDir, "..", "..");

function findAddon() {
  const override = process.env.POLYGLOT_NODE_ADDON;
  if (override) {
    if (fs.existsSync(override)) return override;
    throw new Error(`POLYGLOT_NODE_ADDON does not exist: ${override}`);
  }
  const platform = `${process.platform}-${process.arch}`;
  for (const local of [
    path.join(packageDir, "prebuilds", platform, "polyglot_core.node"),
    path.join(packageDir, "polyglot_core.node"),
  ]) {
    if (fs.existsSync(local)) return local;
  }
  const root = path.join(workspaceRoot, ".polyorch", "build", "node_binding");
  const found = [];
  if (fs.existsSync(root)) {
    const walk = (dir) => {
      for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
        const full = path.join(dir, entry.name);
        if (entry.isDirectory()) {
          walk(full);
        } else if (entry.name === "polyglot_core.node") {
          found.push(full);
        }
      }
    };
    walk(root);
  }
  if (found.length === 0) {
    throw new Error("polyglot_core.node not found under .polyorch/build/node_binding; run `polyorch build target:node_binding` first");
  }
  found.sort();
  return found[0];
}

const addon = require(findAddon());

export function abiVersion() {
  return addon.abiVersion();
}

export function score(label, raw) {
  return addon.score(label, raw);
}

export default { abiVersion, score };
