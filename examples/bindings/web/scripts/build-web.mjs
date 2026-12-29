import fs from "node:fs";
import { stripTypeScriptTypes } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";

const webDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const workspaceRoot = path.resolve(webDir, "..");
const platform = process.platform === "linux" && process.arch === "x64" ? "linux-x64" : `${process.platform}-${process.arch}`;
const staticDir = path.join(workspaceRoot, ".polyorch", "build", "web_ui", platform, "node", "static");
const sourcePath = path.join(webDir, "src", "app.ts");
const outputPath = path.join(staticDir, "app.js");

const source = fs.readFileSync(sourcePath, "utf8");
const output = stripTypeScriptTypes(source, { mode: "strip" });
fs.mkdirSync(staticDir, { recursive: true });
fs.writeFileSync(outputPath, output);
fs.copyFileSync(path.join(webDir, "public", "index.html"), path.join(staticDir, "index.html"));
fs.copyFileSync(path.join(webDir, "public", "app.css"), path.join(staticDir, "app.css"));
fs.writeFileSync(
  path.join(staticDir, "package.json"),
  JSON.stringify({ name: "polyglot-web-ui-static", private: true, type: "module" }, null, 2) + "\n",
);
console.log(`web_ui: built ${staticDir}`);
