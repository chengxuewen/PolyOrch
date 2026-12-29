// Shared custom JS install action for non-CMake binding targets.
// Custom actions are outside the D99 managed install ledger.
const task = polyorch.task;
const fs = polyorch.fs;
const installRoot = "dist/install/bindings";

function fail(message) {
  throw new Error("install_member: " + message);
}

function workspaceVersion() {
  const toml = fs.readFile("rust-core/Cargo.toml");
  const match = /^\s*version\s*=\s*"([^"]+)"/m.exec(toml);
  if (!match) {
    fail("cannot derive workspace version from rust-core/Cargo.toml");
  }
  return match[1];
}

function taskPlatform() {
  const platform = task.platform;
  if (typeof platform !== "string" || !/^[a-z0-9_-]+$/.test(platform)) {
    fail("invalid task platform: " + String(platform));
  }
  return platform;
}

const version = workspaceVersion();
const platform = taskPlatform();
const licenses = [
  ["LICENSE", "share/licenses/LICENSE"],
  ["rust-core/LICENSE", "share/licenses/rust-core.LICENSE"],
];

function collectTree(sourceDir, destinationDir, files) {
  let entries;
  try {
    entries = fs.readDir(sourceDir);
  } catch (_err) {
    fail("missing required source directory: " + sourceDir);
  }
  entries.sort();
  for (const entry of entries) {
    const source = sourceDir + "/" + entry;
    const destination = destinationDir + "/" + entry;
    let st;
    try {
      st = fs.stat(source);
    } catch (_err) {
      fail("missing required install source: " + source);
    }
    if (st.isSymbolicLink || st.isSymlink) {
      fail("refusing symlinked install source: " + source);
    }
    if (st.isDirectory) {
      collectTree(source, destination, files);
    } else if (st.isFile) {
      files.push([source, destination]);
    } else {
      fail("unsupported install source type: " + source);
    }
  }
}

const members = {
  rust_core: {
    files: [
      [
        ".polyorch/build/rust_core/" + platform + "/cargo/package/polyglot_core-" + version + ".crate",
        "bindings/rust/polyglot_core-" + version + ".crate",
      ],
    ],
  },
  python_binding: {
    files: [
      [
        ".polyorch/build/python_binding/" + platform + "/python/dist/polyglot_core_python-" + version + "-py3-none-any.whl",
        "bindings/python/polyglot_core_python-" + version + "-py3-none-any.whl",
      ],
      [
        ".polyorch/build/python_binding/" + platform + "/python/dist/polyglot_core_python-" + version + ".tar.gz",
        "bindings/python/polyglot_core_python-" + version + ".tar.gz",
      ],
    ],
  },
  csharp_binding: {
    files: [
      [
        ".polyorch/build/csharp_binding/" + platform + "/dotnet/pack/PolyglotCSharp." + version + ".nupkg",
        "bindings/csharp/PolyglotCSharp." + version + ".nupkg",
      ],
    ],
  },
  node_binding: {
    files: [
      [
        ".polyorch/build/node_binding/" + platform + "/node/polyglot_core.node",
        "bindings/node/polyglot_core.node",
      ],
      [
        ".polyorch/build/node_binding/" + platform + "/node/polyglot-node-binding-" + version + ".tgz",
        "bindings/node/polyglot-node-binding-" + version + ".tgz",
      ],
    ],
  },
  web_ui: {
    files: () => {
      const staticSource = ".polyorch/build/web_ui/" + platform + "/node/static";
      const files = [];
      collectTree(staticSource, "bindings/web/static", files);
      const destinations = new Set(files.map((entry) => entry[1]));
      for (const required of [
        "bindings/web/static/index.html",
        "bindings/web/static/app.css",
        "bindings/web/static/app.js",
        "bindings/web/static/package.json",
      ]) {
        if (!destinations.has(required)) {
          fail("web build missing required artifact: " + required);
        }
      }
      files.push(["web/server.mjs", "bindings/web/server.mjs"]);
      return files;
    },
  },
};

function normalizePrefix(raw) {
  if (typeof raw !== "string" || raw.length === 0) {
    fail("POLYORCH_INSTALL_PREFIX is required");
  }
  if (raw.indexOf("\\") !== -1 || raw.startsWith("/") || raw.indexOf("\0") !== -1) {
    fail("prefix must be a workspace-relative path: " + raw);
  }
  let normalized = raw;
  while (normalized.length > 1 && normalized.endsWith("/")) {
    normalized = normalized.slice(0, -1);
  }
  const parts = normalized.split("/");
  if (parts.some((part) => part === "" || part === "." || part === "..")) {
    fail("prefix contains an invalid path component: " + raw);
  }
  return normalized;
}

function checkPrefixComponent(rel) {
  let st;
  try {
    st = fs.stat(rel);
  } catch (_err) {
    return false;
  }
  if (st.isSymbolicLink || st.isSymlink) {
    fail("refusing symlinked prefix component: " + rel);
  }
  if (!st.isDirectory) {
    fail("prefix component is not a directory: " + rel);
  }
  return true;
}

function checkSourceFile(rel) {
  let st;
  try {
    st = fs.stat(rel);
  } catch (_err) {
    fail("missing required install source: " + rel);
  }
  if (st.isSymbolicLink || st.isSymlink) {
    fail("refusing symlinked install source: " + rel);
  }
  if (!st.isFile) {
    fail("install source is not a regular file: " + rel);
  }
}

function validateSources(files) {
  for (const [source] of files) {
    checkSourceFile(source);
  }
}

function copyFile(source, destination) {
  const bytes = fs.readFile(source, { binary: true });
  fs.writeFile(destination, bytes);
}

const args = task.args || [];
if (args.length !== 1) {
  fail("expected exactly one member argument, got " + args.length);
}
const member = args[0];
const spec = members[member];
if (!spec) {
  fail("unknown member: " + member);
}
const slot = installRoot + "/" + member;
const outputs = task.outputs || [];
if (outputs.length !== 1 || outputs[0] !== slot) {
  fail("declared outputs must equal exactly [" + slot + "]");
}
const env = task.env || {};
const prefix = normalizePrefix(env.POLYORCH_INSTALL_PREFIX);
if (prefix !== slot) {
  fail("prefix must equal configured target slot " + slot + ", got " + prefix);
}

const prefixParts = ["dist", "dist/install", "dist/install/bindings", slot];
for (const rel of prefixParts) {
  checkPrefixComponent(rel);
}
let existingRootEntries = [];
try {
  existingRootEntries = fs.readDir(installRoot);
} catch (_err) {
  existingRootEntries = [];
}
for (const legacy of ["bindings", "cpp-util", "include", "lib", "share", "metadata"]) {
  if (existingRootEntries.indexOf(legacy) !== -1) {
    fail(
      "legacy staging layout detected (" + installRoot + "/" + legacy + "); run `polyorch clean-staging-root --dry-run` then `--clear-stale-dist` or confirm interactively before installing",
    );
  }
}

const memberFiles = typeof spec.files === "function" ? spec.files() : spec.files;
const files = licenses.concat(memberFiles);
validateSources(files);

if (checkPrefixComponent(slot)) {
  fs.remove(slot, { recursive: true });
}
for (const [source, destination] of files) {
  copyFile(source, slot + "/" + destination);
}
polyorch.log("install_member: installed " + member + " to " + slot);
