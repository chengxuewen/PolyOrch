import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const packageDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const workspaceRoot = path.resolve(packageDir, "..", "..");
const platform = process.platform === "linux" && process.arch === "x64" ? "linux-x64" : `${process.platform}-${process.arch}`;
const buildDir = path.join(workspaceRoot, ".polyorch", "build", "node_binding", platform, "node");
const output = path.join(buildDir, "polyglot_core.node");

function findCoreLibrary() {
  const override = process.env.POLYGLOT_CORE_LIB;
  if (override) {
    if (fs.existsSync(override)) return override;
    throw new Error(`POLYGLOT_CORE_LIB does not exist: ${override}`);
  }
  const root = path.join(workspaceRoot, ".polyorch", "build", "rust_core");
  const found = [];
  if (fs.existsSync(root)) {
    const walk = (dir) => {
      for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
        const full = path.join(dir, entry.name);
        if (entry.isDirectory()) {
          walk(full);
        } else if (/^libpolyglot_core\.(so|dylib|dll)$/.test(entry.name)) {
          found.push(full);
        }
      }
    };
    walk(root);
  }
  if (found.length === 0) {
    throw new Error("libpolyglot_core not found under .polyorch/build/rust_core; run `polyorch build target:rust_core` first");
  }
  found.sort();
  return found[0];
}

function findNodeInclude() {
  const override = process.env.NODE_INCLUDE_DIR;
  if (override) {
    if (fs.existsSync(path.join(override, "node_api.h"))) return override;
    throw new Error(`NODE_INCLUDE_DIR lacks node_api.h: ${override}`);
  }
  const candidate = path.resolve(path.dirname(process.execPath), "..", "include", "node");
  if (fs.existsSync(path.join(candidate, "node_api.h"))) return candidate;
  throw new Error(`node_api.h not found at ${candidate}; set NODE_INCLUDE_DIR`);
}

const coreLib = findCoreLibrary();
const coreDir = path.dirname(coreLib);
const nodeInclude = findNodeInclude();
const source = path.join(packageDir, "native", "addon.c");
const headerDir = path.join(workspaceRoot, "rust-core", "include");
const compiler = process.env.CC || "cc";
fs.mkdirSync(buildDir, { recursive: true });
execFileSync(
  compiler,
  [
    "-shared",
    "-fPIC",
    "-std=c11",
    "-I",
    nodeInclude,
    "-I",
    headerDir,
    source,
    "-L",
    coreDir,
    "-Wl,-rpath,$ORIGIN",
    "-lpolyglot_core",
    "-o",
    output,
  ],
  { stdio: "inherit" },
);
const elfPatch = path.join(workspaceRoot, "packaging", "elf_rpath.py");
const bundledCore = path.join(buildDir, "libpolyglot_core.so.1");
fs.copyFileSync(coreLib, bundledCore);
execFileSync("python3", [elfPatch, output, "$ORIGIN", bundledCore, "$ORIGIN"], { stdio: "inherit" });
try {
  execFileSync("strip", ["--strip-unneeded", output, bundledCore], { stdio: "inherit" });
} catch {
  // strip is optional in some minimal environments; the ELF RPATH patch already ran.
}
console.log(`node_binding: built ${output}`);
