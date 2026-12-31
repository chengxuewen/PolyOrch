#!/usr/bin/env python3
"""PolyOrch thin-forwarder, help, signal-chain and docs tests for `mcp usage`."""

from __future__ import annotations

import json
import os
import pty
import select
import signal
import sqlite3
import subprocess
import sys
import tempfile
import time
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
POLYORCH = os.path.join(ROOT, "polyorch.sh")
MCP_CLI = os.path.join(ROOT, "scripts", "agents", "agents-cli.py")
AGENTSKIT_DEV = os.path.join(ROOT, "tools", "AgentsKit", "scripts", "dev.py")

SCRUB_KEYS = (
    "PYTHONPATH",
    "PYTHONHOME",
    "PYTHONSTARTUP",
    "PYTHONUSERBASE",
    "POLYORCH_AGENTSKIT_DEV",
    "CI",
    "AGENTS_KIT_FORBID_DEV",
    "OPENCODE_DB",
    "TERM",
    "AGENTS_KIT_LANG",
    "AGENTS_KIT_ASSETS",
    "AGENTS_KIT_DEV",
    "AGENTS_KIT_BIN",
    "POLYORCH_INVOKED_PWD",
)


def _clean_env(tmp, extra=None):
    env = dict(os.environ)
    for key in list(env.keys()):
        if key in SCRUB_KEYS or key.startswith("AGENTS_KIT_") or key.startswith("XDG_"):
            env.pop(key, None)
    home = os.path.join(tmp, "home")
    xdg = os.path.join(tmp, "xdg")
    os.makedirs(home, exist_ok=True)
    os.makedirs(xdg, exist_ok=True)
    env["HOME"] = home
    env["XDG_DATA_HOME"] = xdg
    if extra:
        env.update(extra)
    return env


def _run(args, env, cwd=None):
    return subprocess.run(
        args,
        cwd=cwd or ROOT,
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )


def _init_repo(tmp, env):
    repo = os.path.join(tmp, "repo")
    os.makedirs(repo, exist_ok=True)
    proc = _run([sys.executable, AGENTSKIT_DEV, "--repo", repo, "init"], env)
    if proc.returncode != 0:
        raise AssertionError(proc.stderr)
    with open(os.path.join(repo, "pixi.toml"), "w", encoding="utf-8") as handle:
        handle.write(
            "[environments]\nserena = { features = [\"serena\"] }\n"
            "[tasks]\nmcp-serena = \"serena start-mcp-server\"\n"
        )
    proc = _run([sys.executable, AGENTSKIT_DEV, "--repo", repo, "sync"], env)
    if proc.returncode != 0:
        raise AssertionError(proc.stderr)
    return repo


def _create_db(path, repo_dir):
    conn = sqlite3.connect(path)
    conn.execute("CREATE TABLE project (id TEXT PRIMARY KEY, worktree TEXT)")
    conn.execute("CREATE TABLE session_v2 (id TEXT PRIMARY KEY, project_id TEXT, directory TEXT)")
    conn.execute(
        "CREATE TABLE session_message (id TEXT PRIMARY KEY, session_id TEXT, type TEXT, seq INTEGER, time_created INTEGER, time_updated INTEGER, data TEXT)"
    )
    conn.execute(
        "CREATE TABLE session_part (message_id TEXT, session_id TEXT, ordinal INTEGER, type TEXT, call_id TEXT, time_created INTEGER, time_updated INTEGER, data TEXT)"
    )
    conn.execute("INSERT INTO project VALUES ('p1', ?)", (repo_dir,))
    conn.execute("INSERT INTO session_v2 VALUES ('s1', 'p1', ?)", (repo_dir,))
    now_ms = int(time.time() * 1000) - 3600000
    conn.execute(
        "INSERT INTO session_part VALUES (?,?,?,?,?,?,?,?)",
        (
            "m1",
            "s1",
            0,
            "tool",
            "c1",
            now_ms,
            now_ms,
            json.dumps({"name": "local-codegraph_codegraph_explore", "state": {"status": "completed"}}),
        ),
    )
    conn.execute(
        "INSERT INTO session_part VALUES (?,?,?,?,?,?,?,?)",
        (
            "m1",
            "s1",
            1,
            "tool",
            "c2",
            now_ms + 1000,
            now_ms + 1000,
            json.dumps({"name": "local-serena_serena_repl", "state": {"status": "error"}}),
        ),
    )
    conn.commit()
    conn.close()


def _scan_duplicate_parser(text):
    forbidden = (
        "import argparse",
        "ArgumentParser",
        "--watch",
        "--interval",
        "--json",
        "\\x1b",
        "mcp-usage-report.py",
        "STALE",
        "snapshot polling",
    )
    return [token for token in forbidden if token in text]


class McpUsageForwarderTest(unittest.TestCase):
    def test_help_surfaces_and_readme_mirrors(self):
        with tempfile.TemporaryDirectory() as tmp:
            env = _clean_env(tmp)
            proc = _run(["bash", POLYORCH, "-h"], env)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertIn("usage", proc.stdout)
            self.assertIn("sync [--fetch]", proc.stdout)
            self.assertIn("auto-initializes the tools/AgentsKit submodule", proc.stdout)
            proc = _run(["bash", POLYORCH, "agents", "-h"], env)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertIn("Subcommands: sync [--fetch]", proc.stdout)
            self.assertIn("--fetch", proc.stdout)
            proc = _run(["bash", POLYORCH, "mcp", "-h"], env)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertIn("usage", proc.stdout)
            self.assertIn("forwarder", proc.stdout)
            proc = _run(["bash", POLYORCH, "mcp", "usage", "-h"], env)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            for text in ("--since", "--watch", "--interval", "--db", "--repo"):
                self.assertIn(text, proc.stdout)
            for rel, needle in (
                ("README.md", "mcp list|status|pins|setup|sync|index|enable|disable|usage"),
                ("README_zh.md", "mcp list|status|pins|setup|sync|index|enable|disable|usage"),
            ):
                with open(os.path.join(ROOT, rel), encoding="utf-8") as handle:
                    self.assertIn(needle, handle.read())
            with open(os.path.join(ROOT, "README_zh.md"), encoding="utf-8") as handle:
                zh = handle.read()
            self.assertNotIn("POLYORCH_TOOLCHAIN", zh)
            self.assertNotIn("`version`", zh)

    def test_missing_or_invalid_helper_exit_1_even_with_json_and_help(self):
        with tempfile.TemporaryDirectory() as tmp:
            missing = os.path.join(tmp, "no-such-dev.py")
            shim_dir = os.path.join(tmp, "bin")
            os.makedirs(shim_dir)
            marker = os.path.join(tmp, "agents-kit-ran")
            shim = os.path.join(shim_dir, "agents-kit")
            with open(shim, "w", encoding="utf-8") as handle:
                handle.write("#!/bin/sh\ntouch '%s'\n" % marker)
            os.chmod(shim, 0o755)
            base_env = _clean_env(tmp)
            env = _clean_env(
                tmp,
                {
                    "POLYORCH_AGENTSKIT_DEV": missing,
                    "PATH": shim_dir + os.pathsep + base_env.get("PATH", ""),
                },
            )
            for extra in (["-h"], ["--json"], []):
                proc = _run(["bash", POLYORCH, "mcp", "usage"] + extra, env)
                self.assertEqual(proc.returncode, 1, (extra, proc.stdout, proc.stderr))
                self.assertEqual(proc.stdout, "")
                self.assertIn("missing or invalid AgentsKit dev helper", proc.stderr)
                self.assertFalse(os.path.exists(marker))
            link = os.path.join(tmp, "dev-link.py")
            os.symlink(AGENTSKIT_DEV, link)
            env = _clean_env(tmp, {"POLYORCH_AGENTSKIT_DEV": link})
            proc = _run(["bash", POLYORCH, "mcp", "usage", "--json"], env)
            self.assertEqual(proc.returncode, 1)
            self.assertEqual(proc.stdout, "")
            self.assertIn("missing or invalid", proc.stderr)

    def test_forwarding_args_exit_codes_and_temp_repo_override(self):
        with tempfile.TemporaryDirectory() as tmp:
            env = _clean_env(tmp)
            repo = _init_repo(tmp, env)
            db = os.path.join(tmp, "opencode.db")
            _create_db(db, repo)
            proc = _run(
                ["bash", POLYORCH, "mcp", "usage", "--repo", repo, "--db", db, "--json"],
                env,
                cwd=tmp,
            )
            self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
            data = json.loads(proc.stdout)
            self.assertEqual(data["schema"], 1)
            self.assertTrue(data["ok"])
            proc = _run(["bash", POLYORCH, "mcp", "usage", "--repo", repo, "--db", db], env, cwd=tmp)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertIn("local-codegraph", proc.stdout)
            proc = _run(
                ["bash", POLYORCH, "mcp", "usage", "--repo", repo, "--bogus", "--json"], env, cwd=tmp
            )
            self.assertEqual(proc.returncode, 2)
            self.assertEqual(json.loads(proc.stdout)["errors"][0]["code"], "USAGE_INVALID")
            # Relative --repo resolves against the caller invocation cwd, not PolyOrch root.
            proc = _run(
                ["bash", POLYORCH, "mcp", "usage", "--repo", "repo", "--db", db, "--json"],
                env,
                cwd=tmp,
            )
            self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
            self.assertTrue(json.loads(proc.stdout)["ok"])
            # Missing synced cache reports USAGE_REPORT_MISSING through the front door.
            cache = os.path.join(repo, ".cache", "agents-kit", "tools", "mcp-usage-report.py")
            os.unlink(cache)
            proc = _run(["bash", POLYORCH, "mcp", "usage", "--repo", repo, "--json"], env, cwd=tmp)
            self.assertEqual(proc.returncode, 2)
            data = json.loads(proc.stdout)
            self.assertEqual(data["errors"][0]["code"], "USAGE_REPORT_MISSING")
            self.assertIn("agents-kit sync", data["errors"][0]["message"])

    def test_dev_override_is_documented_trust_override_and_forwards_argv(self):
        with tempfile.TemporaryDirectory() as tmp:
            sentinel = os.path.join(tmp, "args.txt")
            helper = os.path.join(tmp, "helper.py")
            with open(helper, "w", encoding="utf-8") as handle:
                handle.write(
                    "#!/usr/bin/env python3\n"
                    "import os, pathlib, sys\n"
                    "pathlib.Path(os.environ['USAGE_SENTINEL']).write_text('|'.join(sys.argv[1:]), encoding='utf-8')\n"
                    "sys.exit(7)\n"
                )
            env = _clean_env(tmp, {"POLYORCH_AGENTSKIT_DEV": helper, "USAGE_SENTINEL": sentinel})
            proc = _run(["bash", POLYORCH, "mcp", "usage", "extra-arg", "--json"], env)
            self.assertEqual(proc.returncode, 7, proc.stderr)
            with open(sentinel, encoding="utf-8") as handle:
                forwarded = handle.read()
            self.assertIn("--repo|%s|mcp|usage|extra-arg|--json" % ROOT, forwarded)

    def test_mcp_forwarded_lifecycle_contract_and_status_pin_state(self):
        with tempfile.TemporaryDirectory() as tmp:
            env = _clean_env(tmp)
            proc = _run(["bash", POLYORCH, "mcp", "-h"], env)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            for word in ("list", "status", "pins", "setup", "sync", "index", "usage", "enable", "disable", "--fetch", "forwarder"):
                self.assertIn(word, proc.stdout)
            proc = _run(["bash", POLYORCH, "mcp", "__unknown__"], env)
            self.assertEqual(proc.returncode, 2)
            proc = _run(["bash", POLYORCH, "mcp", "status"], env)
            self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
            self.assertIn("[mcp] registry: scripts/agents/mcp-servers.json (4 server(s))", proc.stdout)
            self.assertIn("[mcp] toolchain:", proc.stdout)
            self.assertIn("canonical .agents/mcp.json:", proc.stdout)
            proc = _run(["bash", POLYORCH, "mcp", "status", "--json"], env)
            self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
            data = json.loads(proc.stdout)
            self.assertEqual(data["pins"]["registry"], "scripts/agents/mcp-servers.json")
            self.assertEqual(len(data["pins"]["servers"]), 4)
            self.assertEqual(data["pins"]["canonical"]["schema"], 2)
            self.assertIn("local-codegraph", data["pins"]["canonical"]["enabled"])
            proc = _run(["bash", POLYORCH, "mcp", "pins"], env)
            self.assertEqual(proc.returncode, 0, proc.stderr)
            with open(os.path.join(ROOT, "scripts", "agents", "mcp-servers.json"), encoding="utf-8") as handle:
                self.assertEqual(proc.stdout, handle.read())

    def test_forwarded_argv_and_guard_fetch_and_pin_failure(self):
        with tempfile.TemporaryDirectory() as tmp:
            sentinel = os.path.join(tmp, "argv.txt")
            helper = os.path.join(tmp, "helper.py")
            with open(helper, "w", encoding="utf-8") as handle:
                handle.write(
                    "#!/usr/bin/env python3\n"
                    "import os, pathlib, sys\n"
                    "pathlib.Path(os.environ['MCP_ARGV_SENTINEL']).write_text('|'.join(sys.argv[1:]), encoding='utf-8')\n"
                )
            env = _clean_env(tmp, {"POLYORCH_AGENTSKIT_DEV": helper, "MCP_ARGV_SENTINEL": sentinel})
            cases = (
                (["pins"], "--repo|%s|mcp|pins" % ROOT),
                (["setup", "--force"], "--repo|%s|mcp|setup|--force" % ROOT),
                (["sync", "--force", "--fetch"], "--repo|%s|mcp|sync|--force" % ROOT),
                (["index"], "--repo|%s|mcp|index" % ROOT),
                (["enable", "local-playwright"], "--repo|%s|mcp|enable|local-playwright" % ROOT),
                (["disable", "local-playwright"], "--repo|%s|mcp|disable|local-playwright" % ROOT),
                (["status"], "--repo|%s|mcp|status" % ROOT),
            )
            for args, expected in cases:
                proc = _run(["bash", POLYORCH, "mcp"] + args, env)
                self.assertEqual(proc.returncode, 0, proc.stderr)
                with open(sentinel, encoding="utf-8") as handle:
                    self.assertEqual(handle.read(), expected, args)
            os.unlink(sentinel)
            proc = _run(["bash", POLYORCH, "mcp", "status", "--fetch"], env)
            self.assertEqual(proc.returncode, 2)
            self.assertIn("--fetch is accepted only on write commands", proc.stdout + proc.stderr)
            self.assertFalse(os.path.exists(sentinel))
            # Guard negative proof in a temp git repo: pin mismatch fails closed for reads,
            # write auto-init does not create the missing marker; dev override refusal works.
            repo = os.path.join(tmp, "guard-repo")
            os.makedirs(os.path.join(repo, "scripts", "agents"))
            os.makedirs(os.path.join(repo, "tools", "AgentsKit", "scripts"))
            os.makedirs(os.path.join(repo, "docs", "governance"))
            import shutil
            shutil.copy2(MCP_CLI, os.path.join(repo, "scripts", "agents", "agents-cli.py"))
            dev = os.path.join(repo, "tools", "AgentsKit", "scripts", "dev.py")
            with open(dev, "w", encoding="utf-8") as handle:
                handle.write("#!/usr/bin/env python3\nraise SystemExit(0)\n")
            os.chmod(dev, 0o755)
            with open(os.path.join(repo, "docs", "governance", "agentskit-status.json"), "w", encoding="utf-8") as handle:
                json.dump({"pin": "0" * 40}, handle)
            for cmd in (["init", "-q"], ["add", "-A"], ["-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "-m", "init"]):
                subprocess.run(["git", "-C", repo] + cmd, check=True)
            env2 = _clean_env(tmp, {"HOME": os.path.join(tmp, "home2")})
            mcp_script = os.path.join(repo, "scripts", "agents", "agents-cli.py")
            proc = _run([sys.executable, mcp_script, "mcp", "status"], env2, cwd=repo)
            self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
            self.assertIn("pin mismatch", proc.stderr)
            os.rename(dev, dev + ".off")
            proc = _run([sys.executable, mcp_script, "mcp", "status"], env2, cwd=repo)
            self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
            self.assertIn("missing required AgentsKit", proc.stderr)
            proc = _run([sys.executable, mcp_script, "mcp", "setup"], env2, cwd=repo)
            self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
            self.assertFalse(os.path.exists(dev), "write auto-init must not create marker")
            os.rename(dev + ".off", dev)
            os.chmod(dev, 0o755)
            ref_env = _clean_env(tmp, {"POLYORCH_AGENTSKIT_DEV": dev, "AGENTS_KIT_FORBID_DEV": "1"})
            proc = _run([sys.executable, mcp_script, "mcp", "status"], ref_env, cwd=repo)
            self.assertEqual(proc.returncode, 1, proc.stdout + proc.stderr)
            self.assertIn("refused", proc.stderr)

    def test_no_duplicate_parser_scan_and_negative_proof(self):
        with open(MCP_CLI, encoding="utf-8") as handle:
            source = handle.read()
        self.assertEqual(_scan_duplicate_parser(source), [])
        with tempfile.TemporaryDirectory() as tmp:
            planted = os.path.join(tmp, "agents-cli.py")
            with open(planted, "w", encoding="utf-8") as handle:
                handle.write(source + "\n# plant: --watch\nimport argparse\n")
            with open(planted, encoding="utf-8") as handle:
                hits = _scan_duplicate_parser(handle.read())
            self.assertIn("import argparse", hits)
            self.assertIn("--watch", hits)

    @unittest.skipUnless(hasattr(os, "openpty") and os.name != "nt", "POSIX PTY required")
    def test_full_chain_pty_watch_ctrl_c_130_no_traceback_cursor_restore(self):
        with tempfile.TemporaryDirectory() as tmp:
            env = _clean_env(tmp, {"TERM": "xterm-256color"})
            repo = _init_repo(tmp, env)
            db = os.path.join(tmp, "opencode.db")
            _create_db(db, repo)
            master, slave = os.openpty()
            proc = subprocess.Popen(
                [
                    "bash",
                    POLYORCH,
                    "mcp",
                    "usage",
                    "--repo",
                    repo,
                    "--db",
                    db,
                    "--watch",
                    "--interval",
                    "5",
                ],
                cwd=ROOT,
                env=env,
                stdin=slave,
                stdout=slave,
                stderr=slave,
                start_new_session=True,
            )
            os.close(slave)
            data = b""
            try:
                deadline = time.time() + 15
                while time.time() < deadline:
                    ready, _, _ = select.select([master], [], [], 0.2)
                    if ready:
                        chunk = os.read(master, 65536)
                        if chunk:
                            data += chunk
                        if b"local-codegraph" in data and b"\x1b[?25l" in data:
                            break
                    if proc.poll() is not None:
                        break
                self.assertIn(b"\x1b[?25l", data, data[-500:])
                self.assertIn(b"\x1b[H\x1b[2J", data, data[-500:])
                self.assertIn(b"Every 5s", data, data[-500:])
                proc.send_signal(signal.SIGINT)
                rc = proc.wait(timeout=10)
                for _ in range(10):
                    ready, _, _ = select.select([master], [], [], 0.1)
                    if not ready:
                        break
                    try:
                        chunk = os.read(master, 65536)
                    except OSError:
                        break
                    if not chunk:
                        break
                    data += chunk
                self.assertEqual(rc, 130, data[-1000:])
                self.assertIn(b"\x1b[?25h", data)
                self.assertNotIn(b"Traceback", data)
            finally:
                try:
                    if proc.poll() is None:
                        proc.kill()
                        proc.wait(timeout=5)
                except Exception:
                    pass
                os.close(master)


if __name__ == "__main__":
    unittest.main()
