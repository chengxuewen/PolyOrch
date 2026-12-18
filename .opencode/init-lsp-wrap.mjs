#!/usr/bin/env node
// init-lsp-wrap.mjs -- resolve an LSP server, auto-provision project-locally if missing, then spawn it.
//
// Project-local prefixes (gitignored): .agents/.lsp-prefix/node_modules (npm) and
// .agents/.lsp-prefix/py (pip). Never install globally. The launcher (lsp-launch.sh) resolves
// node from the governance pixi env and puts the env bins on PATH first.

import { execFileSync, spawn } from 'node:child_process'
import { accessSync, constants, existsSync, mkdirSync, readdirSync } from 'node:fs'
import { delimiter, dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const HERE = dirname(fileURLToPath(import.meta.url))
const ROOT = resolve(HERE, '..')
const PREFIX = resolve(ROOT, '.agents', '.lsp-prefix')
const NPM_BIN = resolve(PREFIX, 'node_modules', '.bin')
const PY_BIN = resolve(PREFIX, 'py', 'bin')

const NPM_MAP = {
  'typescript-language-server': 'typescript-language-server',
  'pyright-langserver': 'pyright',
  'bash-language-server': 'bash-language-server',
  'vscode-html-language-server': 'vscode-langservers-extracted',
  'remark-language-server': 'remark-language-server',
}

function isExecutable(p) {
  try { accessSync(p, constants.X_OK); return true } catch { return false }
}

function pixiEnvBins() {
  const out = []
  for (const base of ['.agents/.pixi/envs', '.pixi/envs']) {
    const dir = resolve(ROOT, base)
    if (!existsSync(dir)) continue
    try {
      for (const name of readdirSync(dir)) out.push(join(dir, name, 'bin'))
    } catch { /* ignore unreadable */ }
  }
  return out
}

function searchDirs() {
  return [
    ...NPM_BIN.split(delimiter),
    PY_BIN,
    ...pixiEnvBins(),
    ...(process.env.PATH || '').split(delimiter),
  ].filter(Boolean)
}

function findBin(cmd) {
  for (const dir of searchDirs()) {
    const p = join(dir, cmd)
    if (isExecutable(p)) return p
  }
  return null
}

function has(cmd) {
  return Boolean(findBin(cmd))
}

function installNpm(pkg) {
  const npm = findBin('npm')
  if (!npm) {
    console.error(`[init-lsp-wrap] Cannot install ${pkg}: npm not found (run ./polyorch.sh init)`)
    return false
  }
  console.error(`[init-lsp-wrap] Installing ${pkg} into ${NPM_BIN} ...`)
  try {
    mkdirSync(PREFIX, { recursive: true })
    execFileSync(npm, ['install', '--prefix', PREFIX, pkg], { stdio: 'inherit' })
    return has(pkg)
  } catch {
    return false
  }
}

function installPip(pkg) {
  const py = findBin('python3') || findBin('python')
  if (!py) {
    console.error(`[init-lsp-wrap] Cannot install ${pkg}: python3 not found (run ./polyorch.sh init)`)
    return false
  }
  console.error(`[init-lsp-wrap] Installing ${pkg} into ${PY_BIN} ...`)
  try {
    mkdirSync(resolve(PREFIX, 'py'), { recursive: true })
    execFileSync(py, ['-m', 'pip', 'install', '--prefix', resolve(PREFIX, 'py'), pkg], { stdio: 'inherit' })
    return true
  } catch {
    return false
  }
}

function ensureInstalled(cmd) {
  if (has(cmd)) return true

  if (cmd in NPM_MAP) {
    if (!installNpm(NPM_MAP[cmd])) {
      console.error(`[init-lsp-wrap] Failed to install ${NPM_MAP[cmd]}`)
      return false
    }
    return has(cmd)
  }

  if (cmd === 'cmake-language-server') {
    if (!installPip('cmake-language-server')) {
      console.error('[init-lsp-wrap] Failed to install cmake-language-server')
      return false
    }
    return has(cmd)
  }

  if (cmd === 'rust-analyzer') {
    if (has('rustup')) {
      try { execFileSync('rustup', ['component', 'add', 'rust-analyzer'], { stdio: 'inherit' }) } catch { /* fallthrough */ }
      if (has('rust-analyzer')) return true
    }
    console.error('[init-lsp-wrap] rust-analyzer not found. Install Rust (https://rustup.rs) or provide it in PATH.')
    return false
  }

  if (cmd === 'clangd') {
    if (has('mise')) {
      try { execFileSync('mise', ['install', 'clangd'], { stdio: 'inherit' }) } catch { /* fallthrough */ }
      if (has('clangd')) return true
    }
    if ((process.platform === 'darwin') && has('brew')) {
      try { execFileSync('brew', ['install', 'llvm'], { stdio: 'inherit' }) } catch { /* fallthrough */ }
      if (has('clangd')) return true
    }
    console.error('[init-lsp-wrap] clangd not found. Install clang-tools in the governance pixi env or system (e.g. mise install clangd).')
    return false
  }

  console.error(`[init-lsp-wrap] Unknown LSP command: ${cmd}`)
  return false
}

const args = process.argv.slice(2)
if (args.length === 0) {
  console.error('Usage: node init-lsp-wrap.mjs <command> [args...]')
  process.exit(1)
}

const cmd = args[0]
const cmdArgs = args.slice(1)
if (!ensureInstalled(cmd)) {
  console.error(`[init-lsp-wrap] ${cmd} is not available. LSP will not start.`)
  process.exit(1)
}

const exe = findBin(cmd) || cmd
const env = { ...process.env, PATH: searchDirs().join(delimiter) }
const child = spawn(exe, cmdArgs, { stdio: 'inherit', env })
child.on('exit', (code) => process.exit(code ?? 1))
child.on('error', (err) => {
  console.error(`[init-lsp-wrap] Failed to spawn ${cmd}:`, err.message)
  process.exit(1)
})
