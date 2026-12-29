import fs from "node:fs";
import { createServer } from "node:http";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const webDir = path.dirname(fileURLToPath(import.meta.url));
const workspaceRoot = path.resolve(webDir, "..");
const platform = process.platform === "linux" && process.arch === "x64" ? "linux-x64" : `${process.platform}-${process.arch}`;
const localStaticDir = path.join(webDir, "static");
const envPublicDir = process.env.POLYGLOT_WEB_PUBLIC_DIR;
const envStaticDir = process.env.POLYGLOT_WEB_STATIC_DIR;
const defaultPublicDir = envPublicDir
  ? path.resolve(envPublicDir)
  : fs.existsSync(path.join(localStaticDir, "index.html"))
    ? localStaticDir
    : path.join(webDir, "public");
const defaultStaticDir = envStaticDir
  ? path.resolve(envStaticDir)
  : fs.existsSync(path.join(localStaticDir, "app.js"))
    ? localStaticDir
    : path.join(workspaceRoot, ".polyorch", "build", "web_ui", platform, "node", "static");
const MAX_BODY_BYTES = 4096;
const I32_MIN = -2147483648;
const I32_MAX = 2147483647;

function securityHeaders(extra = {}) {
  return {
    "X-Content-Type-Options": "nosniff",
    "X-Frame-Options": "DENY",
    "Referrer-Policy": "no-referrer",
    "Content-Security-Policy":
      "default-src 'self'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'",
    ...extra,
  };
}

function sendText(res, status, text, contentType = "text/plain; charset=utf-8", extra = {}) {
  res.writeHead(status, securityHeaders({ "Content-Type": contentType, ...extra }));
  res.end(text);
}

function sendJson(res, status, payload, extra = {}) {
  res.writeHead(status, securityHeaders({ "Content-Type": "application/json; charset=utf-8", ...extra }));
  res.end(JSON.stringify(payload));
}

function readBody(req) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let size = 0;
    let rejected = false;
    req.on("data", (chunk) => {
      if (rejected) return;
      size += chunk.length;
      if (size > MAX_BODY_BYTES) {
        rejected = true;
        req.resume();
        reject(Object.assign(new Error("request body too large"), { statusCode: 413 }));
        return;
      }
      chunks.push(chunk);
    });
    req.on("end", () => {
      if (!rejected) resolve(Buffer.concat(chunks).toString("utf8"));
    });
    req.on("error", (error) => {
      if (!rejected) reject(error);
    });
  });
}

function resolveAddressFile(explicit) {
  const raw = explicit ?? process.env.POLYGLOT_WEB_ADDRESS_FILE;
  if (!raw) return null;
  return path.isAbsolute(raw) ? raw : path.resolve(process.cwd(), raw);
}

function validatePayload(payload, binding) {
  if (payload === null || typeof payload !== "object" || Array.isArray(payload)) {
    return { status: 400, error: "body must be a JSON object" };
  }
  const label = payload.label;
  const raw = payload.raw;
  if (label !== null && typeof label !== "string") {
    return { status: 400, error: "label must be a string or null" };
  }
  if (typeof label === "string" && label.includes("\u0000")) {
    return { status: 400, error: "label must not contain NUL" };
  }
  if (typeof raw !== "number" || !Number.isFinite(raw) || !Number.isInteger(raw)
      || raw < I32_MIN || raw > I32_MAX) {
    return { status: 400, error: "raw must be a 32-bit integer" };
  }
  try {
    return { status: 200, value: { score: binding.score(label, raw), abiVersion: binding.abiVersion() } };
  } catch (error) {
    return { status: 500, error: error instanceof Error ? error.message : "binding failure" };
  }
}

export function createAppServer(options = {}) {
  const binding = options.binding;
  if (!binding || typeof binding.score !== "function" || typeof binding.abiVersion !== "function") {
    throw new Error("createAppServer requires a binding with score() and abiVersion()");
  }
  const publicDir = options.publicDir ?? defaultPublicDir;
  const staticDir = options.staticDir ?? defaultStaticDir;
  return createServer(async (req, res) => {
    const method = req.method ?? "GET";
    const url = new URL(req.url ?? "/", "http://127.0.0.1");
    if (url.pathname === "/") {
      if (method !== "GET") return sendText(res, 405, "method not allowed", "text/plain; charset=utf-8", { Allow: "GET" });
      return sendText(res, 200, fs.readFileSync(path.join(publicDir, "index.html"), "utf8"), "text/html; charset=utf-8");
    }
    if (url.pathname === "/favicon.ico") {
      if (method !== "GET") return sendText(res, 405, "method not allowed", "text/plain; charset=utf-8", { Allow: "GET" });
      res.writeHead(204, securityHeaders());
      res.end();
      return;
    }
    if (url.pathname === "/app.css") {
      if (method !== "GET") return sendText(res, 405, "method not allowed", "text/plain; charset=utf-8", { Allow: "GET" });
      return sendText(res, 200, fs.readFileSync(path.join(publicDir, "app.css"), "utf8"), "text/css; charset=utf-8");
    }
    if (url.pathname === "/app.js") {
      if (method !== "GET") return sendText(res, 405, "method not allowed", "text/plain; charset=utf-8", { Allow: "GET" });
      if (!fs.existsSync(path.join(staticDir, "app.js"))) {
        return sendText(res, 503, "web build missing; run `pnpm build` or `polyorch build target:web_ui`");
      }
      return sendText(res, 200, fs.readFileSync(path.join(staticDir, "app.js"), "utf8"), "text/javascript; charset=utf-8");
    }
    if (url.pathname === "/api/health") {
      if (method !== "GET") return sendJson(res, 405, { error: "method not allowed" }, { Allow: "GET" });
      return sendJson(res, 200, { status: "ok", abiVersion: binding.abiVersion() });
    }
    if (url.pathname === "/api/score") {
      if (method !== "POST") return sendJson(res, 405, { error: "method not allowed" }, { Allow: "POST" });
      const contentType = (req.headers["content-type"] ?? "").toString().toLowerCase();
      if (!contentType.startsWith("application/json")) {
        return sendJson(res, 415, { error: "Content-Type must be application/json" });
      }
      let body;
      try {
        body = await readBody(req);
      } catch (error) {
        const status = error && typeof error.statusCode === "number" ? error.statusCode : 400;
        return sendJson(res, status, { error: error instanceof Error ? error.message : "invalid body" });
      }
      let payload;
      try {
        payload = JSON.parse(body);
      } catch {
        return sendJson(res, 400, { error: "invalid JSON" });
      }
      const result = validatePayload(payload, binding);
      if (result.status !== 200) {
        return sendJson(res, result.status, { error: result.error });
      }
      return sendJson(res, 200, result.value);
    }
    return sendJson(res, 404, { error: "not found" });
  });
}

export async function startServer(options = {}) {
  let binding = options.binding;
  if (!binding) {
    const entry = options.nodeEntry ?? process.env.POLYGLOT_NODE_ENTRY;
    if (entry) {
      const resolved = path.isAbsolute(entry) ? entry : path.resolve(process.cwd(), entry);
      binding = await import(pathToFileURL(resolved).href);
    } else {
      const localEntry = path.join(webDir, "node", "src", "index.mjs");
      if (fs.existsSync(localEntry)) {
        binding = await import(pathToFileURL(localEntry).href);
      } else {
        binding = await import("../bindings/node/src/index.mjs");
      }
    }
  }
  const host = options.host ?? process.env.HOST ?? "127.0.0.1";
  const portRaw = options.port ?? process.env.PORT ?? "4173";
  const port = typeof portRaw === "number" ? portRaw : Number(String(portRaw));
  if (!Number.isInteger(port) || port < 0 || port > 65535) {
    throw new Error(`invalid port: ${portRaw}`);
  }
  const server = createAppServer({ ...options, binding });
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(port, host, () => resolve());
  });
  const address = server.address();
  const actualPort = typeof address === "object" && address !== null ? address.port : port;
  const addressFile = resolveAddressFile(options.addressFile);
  const writeAddress = () => {
    if (addressFile) {
      fs.mkdirSync(path.dirname(addressFile), { recursive: true });
      fs.writeFileSync(addressFile, JSON.stringify({ host, port: actualPort, pid: process.pid }) + "\n", { mode: 0o600 });
    }
  };
  writeAddress();
  const close = () =>
    new Promise((resolve) => {
      server.close(() => {
        if (addressFile && fs.existsSync(addressFile)) {
          fs.rmSync(addressFile, { force: true });
        }
        resolve();
      });
    });
  return { server, host, port: actualPort, addressFile, close, binding };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const running = await startServer();
  console.log(`polyglot_web_ui: listening on http://${running.host}:${running.port}`);
  const shutdown = async () => {
    await running.close();
    process.exit(0);
  };
  process.on("SIGINT", shutdown);
  process.on("SIGTERM", shutdown);
}
