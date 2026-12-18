#!/usr/bin/env node
// mcp-serve.mjs -- launch one MCP server from the pinned registry (scripts/agents/mcp-servers.json).
//
// Reads the registry, resolves the named server, and spawns it with the inherited env. npm servers
// use their bin name (resolved on PATH, exported by mcp-launch.sh); pixi servers run via `pixi run`.
// This wrapper stays host-neutral: it never hardcodes an absolute root.

import { spawn } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const HERE = dirname(fileURLToPath(import.meta.url))
const ROOT = resolve(HERE, '..', '..')

function arg(name, dflt) {
  const i = process.argv.indexOf(name)
  return i >= 0 && i + 1 < process.argv.length ? process.argv[i + 1] : dflt
}

const registryPath = arg('--from', resolve(HERE, 'mcp-servers.json'))
const name = arg('--name', '')
if (!name) {
  console.error('mcp-serve: missing --name')
  process.exit(2)
}

const registry = JSON.parse(readFileSync(registryPath, 'utf8'))
const spec = registry[name]
if (!spec) {
  console.error(`mcp-serve: unknown server "${name}"`)
  process.exit(2)
}

let cmd
let args
if (spec.kind === 'npm') {
  cmd = spec.bin
  args = [...(spec.args || [])]
  if (spec.browser) args.push('--browser', spec.browser)
  if (spec.headless) args.push('--headless')
} else if (spec.kind === 'pixi') {
  cmd = 'pixi'
  const env = spec.pixi_env ? ['-e', spec.pixi_env] : []
  const manifest = arg('--manifest', resolve(ROOT, '.agents', 'pixi.toml'))
  args = ['run', ...env, '--manifest-path', manifest, spec.task]
} else {
  console.error(`mcp-serve: unsupported kind "${spec.kind}"`)
  process.exit(2)
}

const child = spawn(cmd, args, { stdio: 'inherit', env: process.env, cwd: ROOT })
child.on('exit', (code, signal) => {
  if (signal) process.kill(process.pid, signal)
  else process.exit(code ?? 0)
})
child.on('error', (err) => {
  console.error(`mcp-serve: failed to spawn ${cmd}: ${err.message}`)
  process.exit(127)
})