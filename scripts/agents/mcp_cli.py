#!/usr/bin/env python3
"""mcp_cli.py -- MCP registry lifecycle (status | pins | setup | sync | index | usage).

status   read-only: per pinned server, resolvability, installed version, browser and
         canonical host entry. Always exit 0.
pins     print the pinned registry (scripts/agents/mcp-servers.json) verbatim.
setup    npm servers -> project-local prefix (.npm-prefix, gitignored, no -g);
         pixi servers -> provision their own pixi environment. Idempotent: a server
         already at its pin with a live bin/env/browser is reported as present and
         skipped. `--force` reinstalls. Prints per-server actions and resolved state.
         A missing toolchain is a visible SKIP (exit 3), never a silent no-op.
sync     alias of setup until an incremental cache exists.
index    build the codegraph index; SKIP/3 when the bin is absent.
usage    thin forwarder to the pinned AgentsKit helper: read-only usage report
         (one-shot or watch mode). Default repo is this checkout; explicit --repo
         PATH overrides it. Missing/invalid helper prints a fixed error and exits
         1 (even when JSON output is requested); upstream exit codes/help are
         propagated unchanged. POLYORCH_AGENTSKIT_DEV is the explicit local
         dev/test helper override.

npm and node live inside the pixi env (.agents/.pixi/envs/*/bin) and are NOT on the
GUI-host PATH, so every npm/bin invocation prepends their dirs to PATH (R2/S2 rule).
"""

import glob
import json
import os
import shutil
import stat
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
REGISTRY = os.path.join(HERE, "mcp-servers.json")
AGENTS_MCP = os.path.join(ROOT, ".agents", "mcp.json")
NPX_PREFIX = os.path.join(HERE, ".npm-prefix")
STATE = os.path.join(NPX_PREFIX, "install-state.json")
PIXI_MANIFEST = os.path.join(ROOT, ".agents", "pixi.toml")
SKIP_RC = 3
PREFIX = "[mcp]"


# ---- resolution helpers ---------------------------------------------------
def _npm():
    candidates = []
    for base in (".agents/.pixi", ".pixi"):
        candidates.extend(glob.glob(os.path.join(ROOT, base, "envs", "*", "bin", "npm")))
    for cand in sorted(candidates, reverse=True):
        if os.access(cand, os.X_OK):
            return cand
    return shutil.which("npm") or ""


def _pixi():
    p = shutil.which("pixi")
    if p:
        return p
    home = os.path.join(os.path.expanduser("~"), ".pixi", "bin", "pixi")
    return home if os.access(home, os.X_OK) else ""


def _bin_env(*dirs):
    keep = [d for d in dirs if d]
    npm = _npm()
    if npm:
        keep.append(os.path.dirname(npm))
    env = dict(os.environ)
    env["PATH"] = os.pathsep.join(keep + [env.get("PATH", "")])
    return env


def _npm_run(npm, args, **kw):
    kw.setdefault("env", _bin_env(os.path.dirname(npm)))
    return subprocess.run([npm, *args], **kw)


def _bin_path(binname):
    p = os.path.join(NPX_PREFIX, "node_modules", ".bin", binname)
    return p if os.access(p, os.X_OK) else ""


def _rel(path):
    if not path:
        return "absent"
    try:
        if os.path.abspath(path).startswith(ROOT + os.sep):
            return os.path.relpath(path, ROOT)
    except Exception:
        pass
    return path


# ---- install state --------------------------------------------------------
def _load_state():
    try:
        return json.load(open(STATE, encoding="utf-8"))
    except (OSError, ValueError):
        return {}


def _save_state(state):
    os.makedirs(NPX_PREFIX, exist_ok=True)
    with open(STATE, "w", encoding="utf-8") as fh:
        json.dump(state, fh, indent=2, sort_keys=True)
        fh.write("\n")


def _npm_installed(spec, state):
    got = state.get(spec.get("pkg", ""), {}).get("version")
    return got == spec.get("version") and bool(_bin_path(spec.get("bin", "")))


def _npm_pkg_version(pkg):
    if not pkg:
        return ""
    p = os.path.join(NPX_PREFIX, "node_modules", *pkg.split("/"), "package.json")
    try:
        return json.load(open(p, encoding="utf-8")).get("version", "")
    except (OSError, ValueError):
        return ""


def _pixi_env_dir(spec):
    env = spec.get("pixi_env", "")
    if not env:
        return ""
    for base in (".agents/.pixi", ".pixi"):
        d = os.path.join(ROOT, base, "envs", env)
        if os.path.isdir(d):
            return d
    return ""


def _pixi_installed(spec):
    return bool(_pixi_env_dir(spec))


def _pixi_ready(spec):
    """Return (ready, detail) by probing the pixi env for the pinned version."""
    env_dir = _pixi_env_dir(spec)
    if not env_dir:
        return False, "env absent"
    pixi = _pixi()
    if not pixi:
        return False, "pixi absent"
    probe = [str(item) for item in (spec.get("probe") or [])]
    if not probe:
        return True, "installed"
    env = spec.get("pixi_env", "")
    cmd = [pixi, "run", "-e", env, "--manifest-path", PIXI_MANIFEST] + probe
    try:
        proc = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, timeout=120)
    except Exception as exc:  # noqa: BLE001
        return False, "probe failed: %s" % exc
    output = ((proc.stdout or "") + "\n" + (proc.stderr or "")).strip()
    lines = [line.strip() for line in output.splitlines() if line.strip()]
    if proc.returncode != 0:
        tail = lines[-1] if lines else "exit %d" % proc.returncode
        return False, "probe failed: %s" % tail
    expected = str(spec.get("version", "") or "")
    if expected and expected not in output:
        return False, "version mismatch (expected %s, got %s)" % (
            expected, lines[-1] if lines else "?")
    return True, (lines[-1] if lines else "ok")


def _browsers_dir():
    override = os.environ.get("PLAYWRIGHT_BROWSERS_PATH")
    if override and override != "0":
        return override
    home = os.path.expanduser("~")
    if os.name == "nt":
        base = os.environ.get("LOCALAPPDATA") or os.path.join(home, "AppData", "Local")
        return os.path.join(base, "ms-playwright")
    if sys.platform == "darwin":
        return os.path.join(home, "Library", "Caches", "ms-playwright")
    return os.path.join(home, ".cache", "ms-playwright")


def _browser_entries(browser):
    prefix = {"chromium": "chromium-",
              "chromium-headless-shell": "chromium_headless_shell-"}.get(browser, browser + "-")
    try:
        return sorted(e for e in os.listdir(_browsers_dir()) if e.startswith(prefix))
    except OSError:
        return []


def _browser_present(browser):
    return bool(_browser_entries(browser))


def _browser_version(browser, entry):
    root = os.path.join(_browsers_dir(), entry)
    for rel in ("chrome-linux64/chrome", "chrome-linux/chrome", "chrome-mac/Chromium.app/Contents/MacOS/Chromium"):
        exe = os.path.join(root, rel)
        if not os.access(exe, os.X_OK):
            continue
        try:
            out = subprocess.run([exe, "--version"], capture_output=True, text=True,
                                 timeout=5).stdout.strip()
            if out:
                return out
        except Exception:
            pass
    return ""


def _browser_detail(browser):
    entries = _browser_entries(browser)
    if not entries:
        return "absent (run: mcp setup)"
    entry = entries[-1]
    ver = _browser_version(browser, entry)
    return "%s present at %s%s" % (
        entry, os.path.join(_browsers_dir(), entry),
        (" (" + ver + ")") if ver else "")


def _run_browser_install(cmd, npm, extra_env=None):
    env = _bin_env(os.path.dirname(npm))
    if extra_env:
        env.update(extra_env)
    if cmd[0] == "node":
        env["PATH"] = os.pathsep.join([os.path.join(NPX_PREFIX, "node_modules", ".bin"),
                                       os.path.dirname(npm), env.get("PATH", "")])
    return subprocess.run(cmd, env=env, cwd=HERE).returncode


def _install_playwright_browser(npm, binname):
    """Install the Chromium browser required by the pinned @playwright/mcp package."""
    node = shutil.which("node") or os.path.join(os.path.dirname(npm), "node")
    cli = _bin_path("playwright")
    cmd = None
    if cli:
        cmd = [cli, "install", "chromium"]
    else:
        cand = os.path.join(NPX_PREFIX, "node_modules", "playwright", "cli.js")
        if os.path.isfile(cand) and node:
            cmd = [node, cand, "install", "chromium"]
    if not cmd:
        print("%s: cannot install Playwright browser (playwright CLI absent)" % PREFIX, file=sys.stderr)
        return SKIP_RC
    r = _run_browser_install(cmd, npm)
    if r == 0:
        return 0
    if sys.platform.startswith("linux"):
        override = os.environ.get("POLYORCH_MCP_PLATFORM_OVERRIDE", "ubuntu22.04-x64")
        print("%s: retrying Playwright browser install with PLAYWRIGHT_HOST_PLATFORM_OVERRIDE=%s"
              % (PREFIX, override), file=sys.stderr)
        return _run_browser_install(cmd, npm, {"PLAYWRIGHT_HOST_PLATFORM_OVERRIDE": override})
    return r


# ---- commands -------------------------------------------------------------
def _resolve(spec):
    kind = spec.get("kind", "?")
    if kind == "npm":
        binname = spec.get("bin", "")
        found = _bin_path(binname) or shutil.which(binname)
        installed = _npm_pkg_version(spec.get("pkg", "")) or "not installed"
        text = "pin npm %s@%s -> installed %s; bin %s" % (
            spec.get("pkg", "?"), spec.get("version", "?"), installed,
            _rel(found) if found else "not resolved (run: mcp setup)")
        if spec.get("browser"):
            text += "; browser " + _browser_detail(spec["browser"])
        return text
    if kind == "pixi":
        env = spec.get("pixi_env", "-")
        env_dir = _pixi_env_dir(spec)
        ok, detail = _pixi_ready(spec)
        state = (
            "installed at %s" % _rel(env_dir)
            if ok else "not ready: %s (run: mcp setup)" % detail
        )
        return "pin pixi env %s task %s -> %s (version %s)" % (
            env, spec.get("task", "-"), state, spec.get("version", "?"))
    return kind


def cmd_status():
    try:
        registry = json.load(open(REGISTRY, encoding="utf-8"))
    except OSError:
        print("%s: registry missing (%s)" % (PREFIX, os.path.relpath(REGISTRY, ROOT)))
        return 0
    print("%s registry: %s (%d server(s))" % (PREFIX, _rel(REGISTRY), len(registry)))
    print("%s toolchain: npm=%s; pixi=%s" % (PREFIX, _rel(_npm()), _rel(_pixi())))
    for name, spec in registry.items():
        print("%s %-16s %s" % (PREFIX, name, _resolve(spec)))
    if os.path.exists(AGENTS_MCP):
        config = json.load(open(AGENTS_MCP, encoding="utf-8"))
        if config.get("schema") != 2:
            raise ValueError(".agents/mcp.json must be schema 2")
        servers = [name for name, spec in config.get("servers", {}).items()
                   if isinstance(spec, dict) and spec.get("enabled")]
        print("%s canonical .agents/mcp.json: %d server(s): %s"
              % (PREFIX, len(servers), ", ".join(sorted(servers))))
    return 0


def cmd_pins():
    try:
        sys.stdout.write(open(REGISTRY, encoding="utf-8").read())
    except OSError:
        print("%s: registry missing" % PREFIX)
        return 1
    return 0


def cmd_setup(argv):
    forced = "--force" in argv
    registry = json.load(open(REGISTRY, encoding="utf-8"))
    state = _load_state()
    npm = _npm()
    pixi = _pixi()
    rc = 0
    ready = 0
    changed = 0
    present = 0
    failed = 0
    unavailable = 0

    print("%s setup: registry=%s mode=%s" % (
        PREFIX, _rel(REGISTRY), "force-reinstall" if forced else "idempotent"), flush=True)
    print("%s toolchain: npm=%s; pixi=%s" % (PREFIX, _rel(npm), _rel(pixi)), flush=True)

    for name, spec in registry.items():
        kind = spec.get("kind", "?")
        if kind == "npm":
            if not npm:
                print("%s %-16s SKIP npm absent (provision the pixi env, or install node)"
                      % (PREFIX, name), file=sys.stderr)
                unavailable += 1
                rc = max(rc, SKIP_RC)
                continue
            os.makedirs(NPX_PREFIX, exist_ok=True)
            pkg, ver, binname = spec.get("pkg", ""), spec.get("version", ""), spec.get("bin", "")
            installed = _npm_installed(spec, state)
            browser = spec.get("browser")
            browser_ok = (not browser) or _browser_present(browser)
            did_change = False

            if not forced and installed and browser_ok:
                print("%s %-16s already at pin %s@%s (%s)%s"
                      % (PREFIX, name, pkg, ver, _rel(_bin_path(binname)),
                         "; browser " + _browser_detail(browser) if browser else ""))
                present += 1
                ready += 1
                continue

            if forced or not installed:
                verb = "reinstalling" if forced and installed else "installing"
                print("%s %-16s %s %s@%s ..." % (PREFIX, name, verb, pkg, ver), flush=True)
                r = _npm_run(npm, ["install", "--prefix", NPX_PREFIX, "%s@%s" % (pkg, ver)], cwd=HERE)
                if r.returncode != 0:
                    print("%s %-16s FAILED installing %s@%s (rc=%d)"
                          % (PREFIX, name, pkg, ver, r.returncode), file=sys.stderr)
                    failed += 1
                    rc = max(rc, r.returncode)
                    continue
                state.setdefault(pkg, {})["version"] = ver
                state[pkg]["bin"] = _bin_path(binname)
                _save_state(state)
                did_change = True

            if browser and not browser_ok:
                print("%s %-16s installing Playwright browser %s ..." % (PREFIX, name, browser), flush=True)
                brc = _install_playwright_browser(npm, binname)
                if brc != 0:
                    print("%s %-16s FAILED installing Playwright browser %s (rc=%d)"
                          % (PREFIX, name, browser, brc), file=sys.stderr)
                    failed += 1
                    rc = max(rc, brc)
                    continue
                state.setdefault(pkg, {})["browser"] = browser
                state[pkg]["browser_install"] = _browsers_dir()
                _save_state(state)
                did_change = True
                if not _browser_present(browser):
                    print("%s %-16s FAILED: Playwright browser %s still absent after install"
                          % (PREFIX, name, browser), file=sys.stderr)
                    failed += 1
                    rc = max(rc, SKIP_RC)
                    continue

            resolved_ver = _npm_pkg_version(pkg) or state.get(pkg, {}).get("version", ver)
            print("%s %-16s resolved %s@%s (bin: %s)%s"
                  % (PREFIX, name, pkg, resolved_ver, _rel(_bin_path(binname)),
                     "; browser " + _browser_detail(browser) if browser else ""))
            ready += 1
            if did_change:
                changed += 1
            else:
                present += 1

        elif kind == "pixi":
            if not pixi:
                print("%s %-16s SKIP pixi absent (install pixi, then: mcp setup)"
                      % (PREFIX, name), file=sys.stderr)
                unavailable += 1
                rc = max(rc, SKIP_RC)
                continue
            env = spec.get("pixi_env", "")
            if not env:
                print("%s %-16s SKIP no pixi_env in registry" % (PREFIX, name), file=sys.stderr)
                unavailable += 1
                continue
            env_dir = _pixi_env_dir(spec)
            ok, detail = _pixi_ready(spec)
            if not forced and ok:
                print("%s %-16s already at pin pixi env %s (%s; task %s; %s)"
                      % (PREFIX, name, env, _rel(env_dir), spec.get("task", "-"), detail))
                present += 1
                ready += 1
                continue
            verb = "reinstalling" if forced and env_dir else ("updating" if env_dir else "installing")
            print("%s %-16s %s pixi env '%s' ..." % (PREFIX, name, verb, env), flush=True)
            r = subprocess.run([pixi, "install", "-e", env, "--manifest-path", PIXI_MANIFEST],
                               cwd=ROOT)
            if r.returncode != 0:
                print("%s %-16s FAILED installing pixi env %s (rc=%d)"
                      % (PREFIX, name, env, r.returncode), file=sys.stderr)
                failed += 1
                rc = max(rc, r.returncode)
                continue
            env_dir = _pixi_env_dir(spec)
            if not env_dir:
                print("%s %-16s FAILED: pixi env %s absent after install"
                      % (PREFIX, name, env), file=sys.stderr)
                failed += 1
                rc = max(rc, SKIP_RC)
                continue
            ok, detail = _pixi_ready(spec)
            if not ok:
                print("%s %-16s FAILED: pixi env %s not ready after install (%s)"
                      % (PREFIX, name, env, detail), file=sys.stderr)
                failed += 1
                rc = max(rc, 1)
                continue
            print("%s %-16s resolved pixi env %s (%s; task %s; %s)"
                  % (PREFIX, name, env, _rel(env_dir), spec.get("task", "-"), detail))
            ready += 1
            changed += 1
        else:
            print("%s %-16s SKIP unsupported kind %r" % (PREFIX, name, kind), file=sys.stderr)
            unavailable += 1
            rc = max(rc, SKIP_RC)

    total = len(registry)
    action = "complete" if rc == 0 and failed == 0 and unavailable == 0 else "incomplete"
    print("%s setup %s: %d/%d server(s) ready (%d installed/updated, %d already present, "
          "%d failed, %d unavailable)"
          % (PREFIX, action, ready, total, changed, present, failed, unavailable))
    if rc == 0:
        print("%s PATH hint: %s" % (PREFIX, _rel(os.path.join(NPX_PREFIX, "node_modules", ".bin"))))
        for name, spec in registry.items():
            index_task = spec.get("index_task")
            if index_task and spec.get("kind") == "pixi":
                print("%s %-16s index hint: pixi run --manifest-path %s -e %s %s"
                      % (PREFIX, name, _rel(PIXI_MANIFEST), spec.get("pixi_env", ""), index_task))
        print("%s verify: ./polyorch.sh mcp status && ./polyorch.sh check mcp-probe" % PREFIX)
    return rc


def _usage_helper():
    override = os.environ.get("POLYORCH_AGENTSKIT_DEV")
    path = override or os.path.join(ROOT, "tools", "AgentsKit", "scripts", "dev.py")
    if not os.path.isabs(path):
        base = os.environ.get("POLYORCH_INVOKED_PWD") or os.getcwd()
        path = os.path.abspath(os.path.join(base, path))
    return path


def _valid_regular_file(path):
    try:
        if os.path.islink(path) or not os.path.isfile(path):
            return False
        return stat.S_ISREG(os.stat(path).st_mode)
    except OSError:
        return False


def cmd_usage(rest):
    helper = _usage_helper()
    if not _valid_regular_file(helper):
        print(
            "%s: usage: missing or invalid AgentsKit dev helper (%s); restore tools/AgentsKit or set POLYORCH_AGENTSKIT_DEV"
            % (PREFIX, helper),
            file=sys.stderr,
        )
        return 1
    invoked = os.environ.get("POLYORCH_INVOKED_PWD")
    if invoked and os.path.isdir(invoked):
        try:
            os.chdir(invoked)
        except OSError:
            pass
    argv = [sys.executable, helper, "--repo", ROOT, "mcp", "usage"] + list(rest)
    if os.name != "nt":
        os.execv(sys.executable, argv)
    try:
        return subprocess.run(argv).returncode
    except KeyboardInterrupt:
        return 130


def cmd_index():
    binname = "codegraph"
    binpath = os.path.join(NPX_PREFIX, "node_modules", ".bin", binname)
    exe = binpath if os.access(binpath, os.X_OK) else shutil.which(binname)
    if not exe:
        print("%s: SKIP index -- %s absent (run: mcp setup)" % (PREFIX, binname), file=sys.stderr)
        return SKIP_RC
    env = _bin_env(os.path.dirname(exe))
    if not os.path.isdir(os.path.join(ROOT, ".codegraph")):
        r = subprocess.run([exe, "init"], cwd=ROOT, env=env)
        if r.returncode != 0:
            return r.returncode
    return subprocess.run([exe, "index"], cwd=ROOT, env=env).returncode


def main(argv):
    if len(argv) > 1 and argv[1] in ("-h", "--help"):
        print(__doc__.strip())
        return 0
    cmd = argv[1] if len(argv) > 1 else "status"
    rest = argv[2:]
    if cmd == "status":
        return cmd_status()
    if cmd == "pins":
        return cmd_pins()
    if cmd in ("setup", "sync"):
        return cmd_setup(rest)
    if cmd == "index":
        return cmd_index()
    if cmd == "usage":
        return cmd_usage(rest)
    print("usage: mcp_cli.py status|pins|setup [--force]|sync|index|usage", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
