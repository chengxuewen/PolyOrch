#!/usr/bin/env python3
"""End-to-end MCP probe through the real launcher.

initialize -> notifications/initialized ->:
  - local-playwright: browser_navigate(about:blank) snapshot;
  - memory: isolated temp workspace, search-only pre-index, exact 11-tool allowlist,
    labels/annotation regression, hidden write rejection, text search smoke;
  - any other server: non-empty tools/list.

Memory probe uses the explicit `--probe-mode --probe-root <dir>` launcher channel and
never passes ambient path overrides. Exit 0 success, 3 visible SKIP if unprovisioned,
1 failure, 2 usage/validation.
"""

import hashlib
import json
import os
import select
import shutil
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
if HERE not in sys.path:
    sys.path.insert(0, HERE)
KIT = os.path.join(ROOT, "tools", "AgentsKit")
if KIT not in sys.path:
    sys.path.insert(0, KIT)
from agents_kit import memory_policy as upstream_memory_policy  # noqa: E402
from agents_kit import memory_task as upstream_memory_task  # noqa: E402

POLICY_PATH = os.path.join(HERE, "memory-env-policy.json")


def _resolve_memory_descriptor():
    return upstream_memory_policy.resolve_memory_descriptor(ROOT, policy_path=POLICY_PATH)


def _kit_env():
    env = dict(os.environ)
    existing = env.get("PYTHONPATH")
    env["PYTHONPATH"] = KIT + (os.pathsep + existing if existing else "")
    return env


def _task_command(*args):
    return [
        sys.executable, "-m", "agents_kit.memory_task",
        "--repo", ROOT, "--policy", POLICY_PATH, *args,
    ]

READ_ONLY_MEMORY_WRITE_TOOLS = {
    "bm_write", "bm_edit", "bm_delete", "bm_move",
    "bm_project_create", "bm_project_delete",
}
EXPECTED_MEMORY_TOOLS = {
    "bm_search", "bm_read", "bm_list", "bm_find", "bm_context", "bm_recent",
    "bm_man", "bm_project_list", "bm_schema_validate", "bm_schema_infer",
    "bm_schema_diff",
}


class ProbeError(RuntimeError):
    pass


def _entry(server):
    try:
        data = json.load(open(os.path.join(ROOT, ".mcp.json"), encoding="utf-8"))
    except (OSError, ValueError):
        return {}
    entry = (data.get("mcpServers") or {}).get(server)
    return entry if isinstance(entry, dict) else {}


def send(proc, payload):
    line = json.dumps(payload) + "\n"
    proc.stdin.write(line.encode())
    proc.stdin.flush()


def read_response(proc, want_id, deadline):
    buf = b""
    while time.time() < deadline:
        ready, _, _ = select.select([proc.stdout], [], [], 0.5)
        if not ready:
            continue
        chunk = proc.stdout.readline()
        if not chunk:
            return None
        buf += chunk
        text = buf.decode(errors="replace").strip()
        try:
            msg = json.loads(text)
        except ValueError:
            buf = b""
            continue
        buf = b""
        if msg.get("id") == want_id:
            return msg
    return None


def validate_memory_tools(tools):
    """Raise ProbeError unless tools are exactly the pinned read-only allowlist."""
    if not isinstance(tools, list) or not tools:
        raise ProbeError("server returned no tools")
    names = set()
    for tool in tools:
        if not isinstance(tool, dict):
            raise ProbeError("malformed tool entry")
        name = tool.get("name")
        if not isinstance(name, str) or not name:
            raise ProbeError("tool without a name")
        names.add(name)
        ann = tool.get("annotations") or {}
        if ann.get("readOnlyHint") is not True:
            raise ProbeError("tool %s lacks readOnlyHint=true regression signal" % name)
    if names != EXPECTED_MEMORY_TOOLS:
        missing = sorted(EXPECTED_MEMORY_TOOLS - names)
        extra = sorted(names - EXPECTED_MEMORY_TOOLS)
        raise ProbeError("tool allowlist drift: missing=%s extra=%s" % (missing, extra))
    if names & READ_ONLY_MEMORY_WRITE_TOOLS:
        raise ProbeError("read-only memory server exposed write tools: %s"
                         % sorted(names & READ_ONLY_MEMORY_WRITE_TOOLS))
    return sorted(names)


def _canonical_snapshot():
    result = {}
    base = os.path.join(ROOT, ".agents", "memorys")
    for dirpath, _dirnames, filenames in os.walk(base):
        for filename in sorted(filenames):
            full = os.path.join(dirpath, filename)
            rel = os.path.relpath(full, ROOT).replace(os.sep, "/")
            with open(full, "rb") as handle:
                result[rel] = hashlib.sha256(handle.read()).hexdigest()
    return result


def _repo_cache_snapshot():
    result = {}
    base = os.path.join(ROOT, ".cache", "agents-kit", "memory")
    if not os.path.isdir(base):
        return result
    ignored = {"memory.db-wal", "memory.db-shm", "basic-memory.log"}
    for dirpath, dirnames, filenames in os.walk(base):
        for filename in sorted(filenames):
            if filename in ignored:
                continue
            full = os.path.join(dirpath, filename)
            rel = os.path.relpath(full, ROOT).replace(os.sep, "/")
            try:
                result[rel] = os.stat(full).st_size
            except OSError:
                continue
    return result


def _probe_memory(server, explicit_root):
    try:
        desc = _resolve_memory_descriptor()
    except Exception as exc:
        print("PROBE FAIL: memory descriptor: %s" % exc)
        return 1
    if desc.get("fail_closed"):
        print("PROBE FAIL: descriptor fail-closed: %s" % "; ".join(desc["problems"]))
        return 1
    if not (desc.get("supported") and desc.get("mcp_enabled")):
        print("PROBE FAIL: memory MCP is not active for backend %s" % desc.get("backend"))
        return 1
    requested = server
    if requested and requested not in (desc["server_name"], desc["registry_alias"]):
        print("PROBE FAIL: server %s is not descriptor-resolved memory server %s"
              % (requested, desc["server_name"]))
        return 1
    policy = desc["policy"]
    binary = os.path.join(ROOT, ".agents", ".pixi", "envs", "default", "bin", "basic-memory")
    if not os.access(binary, os.X_OK):
        print("PROBE SKIP: basic-memory not provisioned (run: ./polyorch.sh mcp setup)")
        return 3
    created_root = False
    if explicit_root:
        try:
            root = upstream_memory_task.validate_probe_root(explicit_root, policy)
        except upstream_memory_task.TaskError as exc:
            print("PROBE FAIL: %s" % exc)
            return 2
    else:
        root = tempfile.mkdtemp(prefix="polyorch-memory-probe-", dir=tempfile.gettempdir())
        os.chmod(root, 0o700)
        root = upstream_memory_task.validate_probe_root(root, policy)
        created_root = True
    try:
        notes = os.path.join(root, "notes")
        os.makedirs(notes, mode=0o700, exist_ok=True)
        with open(os.path.join(notes, "seed.md"), "w", encoding="utf-8") as handle:
            handle.write("# Probe Seed\n\nProbe sentinel alpha.\n")
        canon_before = _canonical_snapshot()
        cache_before = _repo_cache_snapshot()
        # Version + search-only pre-index run through the same policy wrapper.
        ver = subprocess.run(
            _task_command("version"),
            cwd=ROOT, env=_kit_env(), capture_output=True, text=True, timeout=60,
        )
        if ver.returncode != 0 or "1.1.0" not in (ver.stdout + ver.stderr):
            raise ProbeError("basic-memory version check failed: %s" % ((ver.stdout + ver.stderr).strip()[:300]))
        reindex = subprocess.run(
            _task_command("reindex-search", "--probe-mode", "--probe-root", root),
            cwd=ROOT, env=_kit_env(), capture_output=True, text=True, timeout=120,
        )
        if reindex.returncode != 0:
            raise ProbeError("search-only pre-index failed: %s" % ((reindex.stdout + reindex.stderr).strip()[:400]))
        cmd = ["bash", os.path.join("scripts", "agents", "mcp-launch.sh"),
               desc["registry_alias"], "--probe-mode", "--probe-root", root]
        env = dict(os.environ)
        env.pop("POLYORCH_MEMORY_PROBE", None)
        proc = subprocess.Popen(
            cmd, cwd=ROOT, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        try:
            send(proc, {"jsonrpc": "2.0", "id": 1, "method": "initialize",
                        "params": {"protocolVersion": "2025-06-18", "capabilities": {},
                                   "clientInfo": {"name": "mcp-probe", "version": "1"}}})
            init = read_response(proc, 1, time.time() + 60)
            if not init:
                raise ProbeError("no initialize response: %s"
                                 % (proc.stderr.read(2000) or b"").decode(errors="replace")[:500])
            send(proc, {"jsonrpc": "2.0", "method": "notifications/initialized"})
            send(proc, {"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})
            resp = read_response(proc, 2, time.time() + 60)
            if not resp or resp.get("error"):
                raise ProbeError("tools/list failed: %s" % json.dumps(resp)[:400])
            names = validate_memory_tools(resp.get("result", {}).get("tools", []))
            # Hidden write tool must be rejected if called.
            send(proc, {"jsonrpc": "2.0", "id": 3, "method": "tools/call",
                        "params": {"name": "bm_write", "arguments": {"content": "x"}}})
            write_resp = read_response(proc, 3, time.time() + 30)
            if not write_resp:
                raise ProbeError("no response to hidden write call")
            if not write_resp.get("error"):
                result = write_resp.get("result") or {}
                if not result.get("isError"):
                    raise ProbeError("hidden write tool call unexpectedly succeeded")
            # Text-only search smoke.
            send(proc, {"jsonrpc": "2.0", "id": 4, "method": "tools/call",
                        "params": {"name": "bm_search",
                                   "arguments": {"query": "Probe sentinel alpha",
                                                  "mode": "text", "project": "main"}}})
            search = read_response(proc, 4, time.time() + 60)
            if not search or search.get("error"):
                raise ProbeError("bm_search failed: %s" % json.dumps(search)[:400])
            payload = json.dumps(search.get("result", {}))
            if "Probe sentinel alpha" not in payload:
                raise ProbeError("bm_search text smoke did not find seeded note")
        finally:
            try:
                proc.stdin.close()
            except Exception:
                pass
            try:
                proc.terminate()
                proc.wait(timeout=5)
            except Exception:
                proc.kill()
        fast_dir = os.path.join(root, "fastembed_cache")
        model_files = []
        if os.path.isdir(fast_dir):
            for dirpath, _dirs, files in os.walk(fast_dir):
                model_files.extend(os.path.join(dirpath, f) for f in files)
        if model_files:
            raise ProbeError("text-only probe created fastembed model files: %s" % model_files[:3])
        if _canonical_snapshot() != canon_before:
            raise ProbeError("canonical .agents/memorys changed during probe")
        if _repo_cache_snapshot() != cache_before:
            raise ProbeError("repo .cache/agents-kit/memory changed during isolated probe")
        print("PROBE OK: memory tools=%d allowlist exact, text search, hidden write rejected, temp root clean"
              % len(names))
        return 0
    except ProbeError as exc:
        print("PROBE FAIL: %s" % exc)
        return 1
    finally:
        if created_root:
            shutil.rmtree(root, ignore_errors=True)


def _launch_non_memory(server):
    entry = _entry(server)
    command = entry.get("command")
    args = entry.get("args")
    if isinstance(command, str) and command and isinstance(args, list):
        cmd = [command] + [str(item) for item in args]
    else:
        cmd = ["bash", os.path.join("scripts", "agents", "mcp-launch.sh"), server]
    env = dict(os.environ)
    for key, value in (entry.get("env") or {}).items():
        env[str(key)] = str(value)
    return subprocess.Popen(
        cmd, cwd=ROOT, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )


def main(argv=None):
    argv = list(sys.argv[1:] if argv is None else argv)
    probe_mode = False
    probe_root = None
    positional = []
    i = 0
    while i < len(argv):
        item = argv[i]
        if item == "--probe-mode":
            probe_mode = True
            i += 1
        elif item == "--probe-root":
            if i + 1 >= len(argv):
                print("usage: mcp_probe.py [--probe-mode --probe-root <dir>] [server]")
                return 2
            probe_root = argv[i + 1]
            i += 2
        elif item in ("-h", "--help"):
            print(__doc__.strip())
            return 0
        elif item.startswith("-"):
            print("mcp_probe.py: unknown option %s" % item, file=sys.stderr)
            return 2
        else:
            positional.append(item)
            i += 1
    if probe_root and not probe_mode:
        print("mcp_probe.py: --probe-root requires --probe-mode", file=sys.stderr)
        return 2
    if probe_mode and probe_root is None:
        print("mcp_probe.py: --probe-mode requires --probe-root <dir>", file=sys.stderr)
        return 2
    server = positional[0] if positional else "local-playwright"
    try:
        desc = _resolve_memory_descriptor()
    except Exception:
        desc = {}
    memory_names = {"local-memory-basic-memory"}
    if desc.get("server_name"):
        memory_names.add(desc["server_name"])
    if desc.get("registry_alias"):
        memory_names.add(desc["registry_alias"])
    if server in memory_names or (probe_mode and server == "local-memory-basic-memory"):
        return _probe_memory(server, probe_root)

    proc = _launch_non_memory(server)
    try:
        send(proc, {"jsonrpc": "2.0", "id": 1, "method": "initialize",
                    "params": {"protocolVersion": "2025-06-18", "capabilities": {},
                               "clientInfo": {"name": "mcp-probe", "version": "1"}}})
        init = read_response(proc, 1, time.time() + 60)
        if not init:
            print("PROBE FAIL: no initialize response")
            print((proc.stderr.read(2000) or b"").decode(errors="replace"))
            return 1
        send(proc, {"jsonrpc": "2.0", "method": "notifications/initialized"})
        if server == "local-playwright":
            send(proc, {"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                        "params": {"name": "browser_navigate",
                                   "arguments": {"url": "about:blank"}}})
            resp = read_response(proc, 2, time.time() + 120)
            if not resp:
                print("PROBE FAIL: no browser_navigate response")
                print((proc.stderr.read(2000) or b"").decode(errors="replace"))
                return 1
            result = json.dumps(resp.get("result", {}))
            if resp.get("error"):
                print("PROBE FAIL: " + json.dumps(resp["error"])[:400])
                return 1
            time.sleep(1)
            snapshot = "snapshot" in result.lower() or "page" in result.lower()
            if snapshot:
                print("PROBE OK: captured snapshot (" + str(len(result)) + " bytes)")
                print(result[:300])
                return 0
            print("PROBE FAIL: response has no page snapshot: " + result[:300])
            return 1
        send(proc, {"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})
        resp = read_response(proc, 2, time.time() + 60)
        if not resp:
            print("PROBE FAIL: no tools/list response")
            print((proc.stderr.read(2000) or b"").decode(errors="replace"))
            return 1
        if resp.get("error"):
            print("PROBE FAIL: " + json.dumps(resp["error"])[:400])
            return 1
        tools = resp.get("result", {}).get("tools", [])
        if not tools:
            print("PROBE FAIL: server returned no tools")
            return 1
        names = sorted(t.get("name", "?") for t in tools)
        print("PROBE OK: %s tools=%d (%s)" % (server, len(tools), ", ".join(names[:6])))
        return 0
    finally:
        try:
            proc.stdin.close()
        except Exception:
            pass
        try:
            proc.terminate()
            proc.wait(timeout=5)
        except Exception:
            proc.kill()


if __name__ == "__main__":
    sys.exit(main())
