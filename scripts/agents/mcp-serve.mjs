#!/usr/bin/env node
// mcp-serve.mjs -- launch one MCP server from the pinned registry (scripts/agents/mcp-servers.json).
//
// For the derived memory server, reads scripts/agents/memory-env-policy.json and spawns with
// the exact literal allowlist + forced security values. Only the explicit long probe channel
// `--probe-mode --probe-root <dir>` is forwarded to the memory wrapper; unknown flags fail closed.

import { spawn } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const HERE = path.dirname(fileURLToPath(import.meta.url))
const ROOT = path.resolve(HERE, '..', '..')
const POLICY = JSON.parse(fs.readFileSync(path.join(HERE, 'memory-env-policy.json'), 'utf8'))

function fail(message, code = 2) {
  console.error(`mcp-serve: ${message}`)
  process.exit(code)
}

const argv = process.argv.slice(2)
let registryPath = path.resolve(HERE, 'mcp-servers.json')
let name = ''
let manifest = path.resolve(ROOT, '.agents', 'pixi.toml')
let probeMode = false
let probeRoot = ''
for (let i = 0; i < argv.length; i += 1) {
  const item = argv[i]
  if (item === '--from' && i + 1 < argv.length) {
    registryPath = argv[++i]
  } else if (item === '--name' && i + 1 < argv.length) {
    name = argv[++i]
  } else if (item === '--manifest' && i + 1 < argv.length) {
    manifest = argv[++i]
  } else if (item === '--probe-mode') {
    probeMode = true
  } else if (item === '--probe-root' && i + 1 < argv.length) {
    probeRoot = argv[++i]
  } else {
    fail(`unknown or incomplete argument: ${item}`)
  }
}
if (!name) fail('missing --name')
if (probeMode && !probeRoot) fail('--probe-mode requires --probe-root <dir>')
if (probeRoot && !probeMode) fail('--probe-root requires --probe-mode')
if (probeMode && name !== POLICY.registry_alias) {
  fail('--probe-mode is only supported for the memory server')
}

const registry = JSON.parse(fs.readFileSync(registryPath, 'utf8'))
const spec = registry[name]
if (!spec) fail(`unknown server "${name}"`)

function inside(child, base) {
  return child !== base && child.startsWith(base + path.sep)
}

function validateProbeRoot(raw) {
  if (!raw || !path.isAbsolute(raw)) fail('probe root must be absolute')
  if (/[\x00-\x1f]/.test(raw)) fail('probe root contains control characters')
  let st
  try {
    st = fs.lstatSync(raw)
  } catch {
    fail('probe root must exist')
  }
  if (st.isSymbolicLink() || !st.isDirectory()) fail('probe root must be a real directory, not a symlink')
  const real = fs.realpathSync(raw)
  const base = fs.realpathSync(os.tmpdir())
  if (!inside(real, base)) fail('probe root must stay under the system temp directory')
  const rel = path.relative(base, real)
  if (!rel || rel.startsWith('..') || path.isAbsolute(rel)) fail('probe root escapes temp base')
  let cur = base
  for (const part of rel.split(path.sep)) {
    cur = path.join(cur, part)
    if (fs.lstatSync(cur).isSymbolicLink()) fail('probe root contains a symlink component')
  }
  if (typeof process.getuid === 'function' && st.uid !== process.getuid()) {
    fail('probe root must be owned by the current user')
  }
  if ((st.mode & 0o077) !== 0) fail('probe root mode must be 0700/private')
  return real
}

function ensurePrivateDirs(root) {
  for (const sub of ['state', 'notes', 'home', 'tmp', 'fastembed_cache']) {
    const dir = path.join(root, sub)
    fs.mkdirSync(dir, { recursive: true, mode: 0o700 })
  }
}

function memoryEnv() {
  const env = {}
  for (const key of POLICY.allow_env) {
    if (process.env[key] !== undefined) env[key] = process.env[key]
  }
  for (const key of [
    'BASIC_MEMORY_CONFIG_DIR',
    'BASIC_MEMORY_HOME',
    'BASIC_MEMORY_DEFAULT_PROJECT',
    'BASIC_MEMORY_MCP_PROJECT',
    'FASTEMBED_CACHE_PATH',
  ]) {
    delete env[key]
  }
  const ambientFast = process.env.FASTEMBED_CACHE_PATH
  if (ambientFast && POLICY.fastembed?.allow_operator_path) {
    try {
      if (!path.isAbsolute(ambientFast)) throw new Error('not absolute')
      const st = fs.lstatSync(ambientFast)
      if (st.isSymbolicLink() || !st.isDirectory()) throw new Error('not a real directory')
      const ownerOk = st.uid === process.getuid()
      const rootOk = st.uid === 0 && (st.mode & 0o022) === 0
      if (!ownerOk && !rootOk) throw new Error('owner/mode rejected')
      env.FASTEMBED_CACHE_PATH = fs.realpathSync(ambientFast)
    } catch (err) {
      console.error(`mcp-serve: warning: ignoring FASTEMBED_CACHE_PATH (${err.message})`)
    }
  }
  const paths = POLICY.path_defaults
  if (probeMode) {
    const real = validateProbeRoot(probeRoot)
    ensurePrivateDirs(real)
    env.BASIC_MEMORY_CONFIG_DIR = path.join(real, 'state')
    env.BASIC_MEMORY_HOME = path.join(real, 'notes')
    env.BASIC_MEMORY_DEFAULT_PROJECT = 'main'
    env.BASIC_MEMORY_MCP_PROJECT = 'main'
    env.FASTEMBED_CACHE_PATH = path.join(real, 'fastembed_cache')
    env.HOME = path.join(real, 'home')
    env.TMPDIR = path.join(real, 'tmp')
  } else {
    env.BASIC_MEMORY_CONFIG_DIR = path.resolve(ROOT, paths.BASIC_MEMORY_CONFIG_DIR)
    env.BASIC_MEMORY_HOME = path.resolve(ROOT, paths.BASIC_MEMORY_HOME)
    env.BASIC_MEMORY_DEFAULT_PROJECT = paths.BASIC_MEMORY_DEFAULT_PROJECT
    env.BASIC_MEMORY_MCP_PROJECT = paths.BASIC_MEMORY_MCP_PROJECT
  }
  env.POLYORCH_AGENT_ROOT = ROOT
  for (const [key, value] of Object.entries(POLICY.forced_env)) env[key] = String(value)
  return env
}

let cmd
let args
let env = process.env
if (spec.kind === 'npm') {
  cmd = spec.bin
  args = [...(spec.args || [])]
  if (spec.browser) args.push('--browser', spec.browser)
  if (spec.headless) args.push('--headless')
} else if (spec.kind === 'pixi') {
  cmd = process.env.PIXI_BIN && fs.existsSync(process.env.PIXI_BIN) ? process.env.PIXI_BIN : 'pixi'
  const envArgs = spec.pixi_env ? ['-e', spec.pixi_env] : []
  args = ['run', ...envArgs, '--manifest-path', manifest, spec.task]
  if (name === POLICY.registry_alias) {
    env = memoryEnv()
    if (probeMode) args.push('--probe-mode', '--probe-root', probeRoot)
  }
} else {
  fail(`unsupported kind "${spec.kind}"`)
}

const child = spawn(cmd, args, { stdio: 'inherit', env, cwd: ROOT })
child.on('exit', (code, signal) => {
  if (signal) process.kill(process.pid, signal)
  else process.exit(code ?? 0)
})
child.on('error', (err) => {
  fail(`failed to spawn ${cmd}: ${err.message}`, 127)
})
