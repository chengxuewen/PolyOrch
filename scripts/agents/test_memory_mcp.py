#!/usr/bin/env python3
"""Deterministic required tests for memory MCP governance (Python-only, no engine/Node/Pixi).

Covers policy schema, descriptor/gate behavior, launcher arg contract (fake node),
task wrapper env/path validation, freshness seam with temp fixtures, always-on rules,
adapted skill attribution/trigger alignment, and generated config static parity.
"""

from __future__ import annotations

import hashlib
import importlib.util
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
if HERE not in sys.path:
    sys.path.insert(0, HERE)
KIT = os.path.join(ROOT, "tools", "AgentsKit")
if KIT not in sys.path:
    sys.path.insert(0, KIT)

from agents_kit import memory_policy  # noqa: E402
from agents_kit import memory_task  # noqa: E402
from agents_kit.memory import memory_freshness  # noqa: E402

POLICY_PATH = os.path.join(HERE, "memory-env-policy.json")


def resolve_descriptor(repo_root):
    return memory_policy.resolve_memory_descriptor(repo_root, policy_path=POLICY_PATH)


def _load(name, filename):
    path = os.path.join(HERE, filename)
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


mcp_probe = _load("mcp_probe", "mcp_probe.py")
agents_cli = _load("agents_cli", "agents-cli.py")


class PolicyAndDescriptorTest(unittest.TestCase):
    def test_policy_schema_literal_keys_and_forced_values(self):
        policy = memory_policy.load_memory_env_policy(POLICY_PATH)
        self.assertEqual(policy["schema"], 1)
        self.assertEqual(policy["backend"], "basic-memory")
        self.assertEqual(policy["version"], "1.1.0")
        self.assertEqual(policy["registry_alias"], "local-memory-basic-memory")
        self.assertEqual(policy["server"], "local-memory-basic-memory")
        expected = {
            "BASIC_MEMORY_READ_ONLY": "true",
            "BASIC_MEMORY_INDEX_CHANGES": "false",
            "BASIC_MEMORY_AUTO_UPDATE": "false",
            "BASIC_MEMORY_NO_PROMOS": "1",
            "BASIC_MEMORY_CLOUD_PROMO_OPT_OUT": "true",
            "BASIC_MEMORY_FORCE_LOCAL": "true",
            "BASIC_MEMORY_EXPLICIT_ROUTING": "true",
            "FASTMCP_CHECK_FOR_UPDATES": "off",
            "HF_HUB_DISABLE_TELEMETRY": "1",
        }
        for key, value in expected.items():
            self.assertEqual(policy["forced_env"][key], value, key)
        allow = set(policy["allow_env"])
        self.assertIn("PIXI_BIN", allow)
        self.assertIn("FASTEMBED_CACHE_PATH", allow)
        self.assertNotIn("USERPROFILE", allow)
        self.assertNotIn("BASIC_MEMORY_CLOUD_API_KEY", allow)
        self.assertEqual(policy["path_defaults"]["workspace"], ".cache/agents-kit/memory/basic-memory")
        self.assertFalse(os.path.exists(os.path.join(HERE, "memory_descriptor.py")))
        with tempfile.TemporaryDirectory() as tmp:
            bad = os.path.join(tmp, "policy.json")
            mutated = dict(policy, schema=2)
            with open(bad, "w", encoding="utf-8") as handle:
                json.dump(mutated, handle)
            with self.assertRaises(memory_policy.MemoryPolicyError):
                memory_policy.load_memory_env_policy(bad)
            mutated = dict(policy)
            mutated.pop("forced_env")
            with open(bad, "w", encoding="utf-8") as handle:
                json.dump(mutated, handle)
            with self.assertRaises(memory_policy.MemoryPolicyError):
                memory_policy.load_memory_env_policy(bad)

    def test_descriptor_default_custom_override_and_unsupported_backends(self):
        desc = resolve_descriptor(ROOT)
        self.assertFalse(desc["fail_closed"])
        self.assertEqual(desc["backend"], "basic-memory")
        self.assertEqual(desc["server_name"], "local-memory-basic-memory")
        self.assertEqual(desc["registry_alias"], "local-memory-basic-memory")
        self.assertEqual(len(desc["read_only_tools"]), 11)
        with tempfile.TemporaryDirectory() as tmp:
            os.makedirs(os.path.join(tmp, ".agents"))
            os.makedirs(os.path.join(tmp, "tools"))
            os.symlink(os.path.join(ROOT, "tools", "AgentsKit"), os.path.join(tmp, "tools", "AgentsKit"))
            targets = os.path.join(tmp, ".agents", "targets.json")
            for value, check in (
                ({"backend": "basic-memory", "mcp_server": "custom-memory"}, "custom"),
                ("markdown", "disabled"),
                ("none", "disabled"),
                ("reme", "unsupported"),
                ("sqlite-fts5", "unsupported"),
            ):
                with open(targets, "w", encoding="utf-8") as handle:
                    json.dump({"schema": 3, "memory": value}, handle)
                d = resolve_descriptor(tmp)
                if check == "custom":
                    self.assertEqual(d["server_name"], "custom-memory")
                    self.assertEqual(d["registry_alias"], "local-memory-basic-memory")
                    self.assertFalse(d["fail_closed"])
                elif check == "disabled":
                    self.assertEqual(d["server_name"], "")
                    self.assertFalse(d["mcp_enabled"])
                    self.assertFalse(d["fail_closed"])
                else:
                    self.assertTrue(d["fail_closed"])
                    self.assertFalse(d["supported"])
                    self.assertTrue(d["problems"])

    def test_tool_routing_rule_matches_mcp_config_and_memory_descriptor(self):
        mcp_cfg = json.load(open(os.path.join(ROOT, ".agents/mcp.json"), encoding="utf-8"))
        servers = {
            name for name, spec in mcp_cfg.get("servers", {}).items()
            if isinstance(spec, dict) and spec.get("enabled")
        }
        desc = resolve_descriptor(ROOT)
        self.assertFalse(desc["fail_closed"])
        self.assertEqual(desc["backend"], "basic-memory")
        allowed = set(servers)
        if desc.get("supported") and desc.get("mcp_enabled") and desc.get("server_name"):
            allowed.add(desc["server_name"])
            if desc.get("registry_alias"):
                allowed.add(desc["registry_alias"])
        rule_text = open(
            os.path.join(ROOT, ".agents/rules/common/tool-routing.md"), encoding="utf-8"
        ).read()

        def word_present(name, text):
            return bool(re.search(r"(?<![A-Za-z0-9._-])%s(?![A-Za-z0-9._-])" % re.escape(name), text))

        for name in sorted(allowed):
            self.assertTrue(word_present(name, rule_text), "active server missing from router: " + name)
        routed = set(re.findall(r"\blocal-[a-z0-9-]+\b", rule_text))
        routed.update(re.findall(r'tools\["([A-Za-z0-9][A-Za-z0-9._-]*)"\]', rule_text))
        self.assertEqual(sorted(routed - allowed), [], "router names unknown/inactive server")
        opencode = json.load(open(os.path.join(ROOT, ".opencode/opencode.json"), encoding="utf-8"))
        self.assertTrue(
            any(str(i).endswith("tool-routing.md") for i in opencode.get("instructions", [])),
            "tool-routing.md must be mounted in opencode instructions[]",
        )

class LauncherAndWrapperTest(unittest.TestCase):
    def test_launcher_forwards_probe_flags_and_rejects_bad_args_with_fake_node(self):
        env = dict(os.environ, NODE_BIN="/bin/echo")
        ok = subprocess.run(
            ["bash", os.path.join(HERE, "mcp-launch.sh"),
             "local-memory-basic-memory", "--probe-mode", "--probe-root", "/tmp/x"],
            env=env, capture_output=True, text=True,
        )
        self.assertEqual(ok.returncode, 0, ok.stderr)
        self.assertIn("--probe-mode --probe-root /tmp/x", ok.stdout)
        bad = subprocess.run(
            ["bash", os.path.join(HERE, "mcp-launch.sh"),
             "local-memory-basic-memory", "--bad-flag"],
            env=env, capture_output=True, text=True,
        )
        self.assertEqual(bad.returncode, 2)
        bad2 = subprocess.run(
            ["bash", os.path.join(HERE, "mcp-launch.sh"),
             "local-codegraph", "--probe-mode", "--probe-root", "/tmp/x"],
            env=env, capture_output=True, text=True,
        )
        self.assertEqual(bad2.returncode, 2)
        bad3 = subprocess.run(
            ["bash", os.path.join(HERE, "mcp-launch.sh"),
             "local-memory-basic-memory", "--probe-mode"],
            env=env, capture_output=True, text=True,
        )
        self.assertEqual(bad3.returncode, 2)

    def test_probe_root_validation_and_ambient_env_isolation(self):
        self.assertFalse(os.path.exists(os.path.join(HERE, "memory_task.py")))
        policy = memory_policy.load_memory_env_policy(POLICY_PATH)
        tmp = tempfile.mkdtemp(prefix="memory-test-", dir="/tmp")
        os.chmod(tmp, 0o700)
        try:
            real = memory_task.validate_probe_root(tmp, policy)
            self.assertEqual(real, os.path.realpath(tmp))
            with self.assertRaises(memory_task.TaskError):
                memory_task.validate_probe_root("relative/root", policy)
            with self.assertRaises(memory_task.TaskError):
                memory_task.validate_probe_root(ROOT, policy)
            loose = tempfile.mkdtemp(prefix="memory-loose-", dir="/tmp")
            try:
                os.chmod(loose, 0o755)
                with self.assertRaises(memory_task.TaskError):
                    memory_task.validate_probe_root(loose, policy)
            finally:
                shutil.rmtree(loose, ignore_errors=True)
            if os.name != "nt":
                link = tmp + "-link"
                os.symlink(tmp, link)
                try:
                    with self.assertRaises(memory_task.TaskError):
                        memory_task.validate_probe_root(link, policy)
                finally:
                    os.unlink(link)
            hostile = {
                "BASIC_MEMORY_READ_ONLY": "false",
                "BASIC_MEMORY_FORCE_LOCAL": "false",
                "BASIC_MEMORY_EXPLICIT_ROUTING": "false",
                "BASIC_MEMORY_INDEX_CHANGES": "true",
                "BASIC_MEMORY_CONFIG_DIR": "/home/evil",
                "BASIC_MEMORY_CLOUD_API_KEY": "secret-canary",
                "HF_HUB_DISABLE_TELEMETRY": "0",
                "PATH": "/usr/bin:/bin",
                "HOME": "/home/evil",
            }
            env = memory_task.build_env(
                probe_root=tmp, base_env=hostile, repo_root=ROOT, policy=policy
            )
            self.assertEqual(env["BASIC_MEMORY_READ_ONLY"], "true")
            self.assertEqual(env["BASIC_MEMORY_FORCE_LOCAL"], "true")
            self.assertEqual(env["BASIC_MEMORY_EXPLICIT_ROUTING"], "true")
            self.assertEqual(env["BASIC_MEMORY_INDEX_CHANGES"], "false")
            self.assertEqual(env["HF_HUB_DISABLE_TELEMETRY"], "1")
            self.assertNotIn("BASIC_MEMORY_CLOUD_API_KEY", env)
            self.assertTrue(env["BASIC_MEMORY_CONFIG_DIR"].startswith(os.path.realpath(tmp)))
            self.assertTrue(env["BASIC_MEMORY_HOME"].startswith(os.path.realpath(tmp)))
            self.assertTrue(env["FASTEMBED_CACHE_PATH"].startswith(os.path.realpath(tmp)))
            normal = memory_task.build_env(
                base_env=hostile, repo_root=ROOT, policy=policy
            )
            self.assertTrue(normal["BASIC_MEMORY_CONFIG_DIR"].startswith(ROOT))
            self.assertNotIn("BASIC_MEMORY_CLOUD_API_KEY", normal)
        finally:
            shutil.rmtree(tmp, ignore_errors=True)

    def test_fastembed_path_validation_hostile_values_rejected(self):
        policy = memory_policy.load_memory_env_policy(POLICY_PATH)
        with tempfile.TemporaryDirectory() as tmp:
            os.chmod(tmp, 0o700)
            self.assertEqual(memory_task.validate_fastembed_path(tmp, policy), os.path.realpath(tmp))
            with self.assertRaises(memory_task.TaskError):
                memory_task.validate_fastembed_path("relative/cache", policy)
            with self.assertRaises(memory_task.TaskError):
                memory_task.validate_fastembed_path(os.path.join(tmp, "missing"), policy)
            if os.name != "nt":
                link = tmp + "-link"
                os.symlink(tmp, link)
                try:
                    with self.assertRaises(memory_task.TaskError):
                        memory_task.validate_fastembed_path(link, policy)
                finally:
                    os.unlink(link)
            env = memory_task.build_env(
                base_env={"FASTEMBED_CACHE_PATH": "relative/bad", "PATH": "/usr/bin:/bin"},
                repo_root=ROOT, policy=policy,
            )
            self.assertNotIn("FASTEMBED_CACHE_PATH", env)

    def test_probe_validator_rejects_tool_drift_missing_annotation_and_write(self):
        good = [
            {"name": name, "annotations": {"readOnlyHint": True}}
            for name in sorted(mcp_probe.EXPECTED_MEMORY_TOOLS)
        ]
        self.assertEqual(len(mcp_probe.validate_memory_tools(good)), 11)
        bad_extra = good + [{"name": "bm_unknown", "annotations": {"readOnlyHint": True}}]
        with self.assertRaises(mcp_probe.ProbeError):
            mcp_probe.validate_memory_tools(bad_extra)
        bad_missing_ann = [dict(item, annotations={}) for item in good]
        with self.assertRaises(mcp_probe.ProbeError):
            mcp_probe.validate_memory_tools(bad_missing_ann)
        bad_write = [dict(good[0], name="bm_write")]
        with self.assertRaises(mcp_probe.ProbeError):
            mcp_probe.validate_memory_tools(bad_write)


class FreshnessAndRulesTest(unittest.TestCase):
    def test_freshness_injectable_root_temp_fixtures(self):
        self.assertFalse(hasattr(agents_cli, "memory_freshness"))
        with tempfile.TemporaryDirectory() as tmp:
            canon = os.path.join(tmp, "canon")
            mirror = os.path.join(tmp, "mirror")
            os.makedirs(os.path.join(canon, "decisions"))
            os.makedirs(os.path.join(mirror, "decisions"))
            idx = os.path.join(tmp, "memory.db")
            with open(os.path.join(canon, "status.md"), "w", encoding="utf-8") as h:
                h.write("# Status\n")
            with open(os.path.join(canon, "decisions", "D1.md"), "w", encoding="utf-8") as h:
                h.write("# D1\n")
            info = memory_freshness(canon, mirror, idx)
            self.assertEqual(info["state"], "stale")
            self.assertIn("status.md", info["missing"])
            for rel in ("status.md", "decisions/D1.md"):
                src = os.path.join(canon, *rel.split("/"))
                dst = os.path.join(mirror, *rel.split("/"))
                shutil.copy2(src, dst)
            # index absent -> index-behind
            info = memory_freshness(canon, mirror, idx)
            self.assertEqual(info["state"], "index-behind")
            open(idx, "w").close()
            info = memory_freshness(canon, mirror, idx)
            self.assertEqual(info["state"], "fresh")
            # mirror newer than index
            os.utime(idx, (1, 1))
            info = memory_freshness(canon, mirror, idx)
            self.assertEqual(info["state"], "index-behind")
            # changed content
            with open(os.path.join(mirror, "status.md"), "w", encoding="utf-8") as h:
                h.write("# Changed\n")
            info = memory_freshness(canon, mirror, idx)
            self.assertIn("status.md", info["changed"])
            # extra file
            with open(os.path.join(mirror, "extra.md"), "w", encoding="utf-8") as h:
                h.write("# Extra\n")
            info = memory_freshness(canon, mirror, idx)
            self.assertIn("extra.md", info["extra"])
            # missing canonical -> missing
            empty = os.path.join(tmp, "empty")
            os.makedirs(empty)
            self.assertEqual(memory_freshness(empty, mirror, idx)["state"], "missing")

    def test_status_block_uses_upstream_freshness_and_keeps_output(self):
        old_root = agents_cli.ROOT
        with tempfile.TemporaryDirectory() as tmp:
            os.makedirs(os.path.join(tmp, ".agents", "memorys"))
            with open(os.path.join(tmp, ".agents", "memorys", "status.md"), "w", encoding="utf-8") as h:
                h.write("# Status\n")
            with open(os.path.join(tmp, ".agents", "targets.json"), "w", encoding="utf-8") as h:
                json.dump({"schema": 3, "memory": "basic-memory"}, h)
            os.makedirs(os.path.join(tmp, "tools"))
            os.symlink(
                os.path.join(ROOT, "tools", "AgentsKit"),
                os.path.join(tmp, "tools", "AgentsKit"),
            )
            ws = os.path.join(tmp, ".cache", "agents-kit", "memory", "basic-memory")
            os.makedirs(os.path.join(ws, "notes"))
            os.makedirs(os.path.join(ws, "state"))
            mirror = os.path.join(ws, "notes", "status.md")
            with open(mirror, "w", encoding="utf-8") as h:
                h.write("# Status\n")
            idx = os.path.join(ws, "state", "memory.db")
            open(idx, "w").close()
            os.utime(mirror, (100, 100))
            os.utime(idx, (200, 200))
            agents_cli.ROOT = tmp
            try:
                lines = agents_cli._memory_status_block()
                self.assertTrue(lines[0].startswith("memory freshness: fresh"), lines)
                self.assertIn("canonical=1 files", lines[0])
                self.assertIn("index=present", lines[0])
                self.assertTrue(lines[-1].startswith("  refresh: "), lines)
                # Planted violation: drop the mirror note -> stale with missing path.
                os.unlink(mirror)
                lines = agents_cli._memory_status_block()
                self.assertTrue(lines[0].startswith("memory freshness: stale"), lines)
                self.assertIn("  missing in mirror: status.md", lines)
            finally:
                agents_cli.ROOT = old_root

    def test_always_on_rules_agents_quota_and_skill_attribution(self):
        routing = open(os.path.join(ROOT, ".agents/rules/common/tool-routing.md"), encoding="utf-8").read()
        for needle in (
            "local-memory-basic-memory", "directly", "append-only", "secret",
            "memory-index", "untrusted", "memory-mcp-runbook.md", "Derived memory server",
        ):
            self.assertIn(needle, routing)
        agents = open(os.path.join(ROOT, ".agents/rules/common/agents.md"), encoding="utf-8").read()
        self.assertNotIn("memory_create_entities", agents)
        self.assertIn("| MCP servers | 3 |", agents)
        lesson = open(os.path.join(ROOT, ".agents/rules/common/lesson-memory.md"), encoding="utf-8").read()
        self.assertIn("tool-routing.md", lesson)
        opencode = json.load(open(os.path.join(ROOT, ".opencode/opencode.json"), encoding="utf-8"))
        self.assertNotIn(".agents/rules/common/lesson-memory.md", opencode.get("instructions", []))

        local_skill = open(".agents/skills/memory-curation/SKILL.md", encoding="utf-8").read()
        upstream_skill = open(
            os.path.join(ROOT, "tools/AgentsKit/.agents/skills/memory-curation/SKILL.md"),
            encoding="utf-8",
        ).read()
        self.assertNotEqual(
            hashlib.sha256(local_skill.encode()).hexdigest(),
            hashlib.sha256(upstream_skill.encode()).hexdigest(),
        )
        self.assertIn("Attribution:", local_skill)
        self.assertIn("MIT", local_skill)
        self.assertIn("e786258", local_skill)
        self.assertNotIn("Propose before promoting", local_skill)
        triggers = open(os.path.join(ROOT, ".agents/skills/TRIGGERS.md"), encoding="utf-8").read()
        self.assertIn("memory-curation", triggers)
        notices = open(os.path.join(ROOT, "THIRD_PARTY_NOTICES"), encoding="utf-8").read()
        self.assertIn("memory-curation", notices)
        self.assertIn("e7862589037af74b5deaa6082da4935044c473d3", notices)
        # Host skill policy preserved after the upstream skill gate migration:
        # globally unique and the memory-curation description carries its frozen
        # trigger phrases without propose/staging wording; skill files stay <=800 lines.
        rows = []
        for line in triggers.splitlines():
            if not line.startswith("|"):
                continue
            cells = [c.strip() for c in line.strip().strip("|").split("|")]
            if len(cells) < 3:
                continue
            owner = re.search(r"`([a-z0-9-]+)`", cells[2])
            if owner:
                rows.append((owner.group(1), re.findall(r"`([^`]+)`", cells[1])))
        owners = [owner for owner, _phrases in rows]
        self.assertEqual(len(owners), len(set(owners)), "duplicate TRIGGERS.md owner")
        phrases = [p.strip().lower() for _owner, ps in rows for p in ps if p.strip()]
        self.assertEqual(len(phrases), len(set(phrases)), "duplicate TRIGGERS.md phrase")
        mem_phrases = [p for owner, ps in rows if owner == "memory-curation" for p in ps]
        self.assertTrue(mem_phrases)
        fm = re.match(r"^---\s*\n(.*?)\n---", local_skill, re.S).group(1)
        desc_match = re.search(r"^description:\s*(.+)$", fm, re.M)
        self.assertIsNotNone(desc_match)
        desc = desc_match.group(1).strip().strip('"').strip("'")
        for phrase in mem_phrases:
            self.assertIn(phrase.lower(), desc.lower())
        self.assertNotIn("propose", desc.lower())
        self.assertNotIn("staging", desc.lower())
        for name in sorted(os.listdir(os.path.join(ROOT, ".agents/skills"))):
            skill_path = os.path.join(ROOT, ".agents/skills", name, "SKILL.md")
            if os.path.isfile(skill_path):
                with open(skill_path, encoding="utf-8") as handle:
                    line_count = len(handle.read().splitlines())
                self.assertLessEqual(line_count, 800, name + "/SKILL.md exceeds 800 lines")

    def test_generated_configs_pixi_static_and_no_inline_default(self):
        policy = json.load(open(os.path.join(HERE, "memory-env-policy.json"), encoding="utf-8"))
        mcp_cfg = json.load(open(os.path.join(ROOT, ".mcp.json"), encoding="utf-8"))
        mem = mcp_cfg["mcpServers"]["local-memory-basic-memory"]
        for key, value in policy["forced_env"].items():
            self.assertEqual(mem["env"].get(key), value, key)
        opencode = json.load(open(os.path.join(ROOT, ".opencode/opencode.json"), encoding="utf-8"))
        self.assertEqual(
            opencode["mcp"]["local-memory-basic-memory"]["environment"],
            mem["env"],
        )
        pixi = open(os.path.join(ROOT, ".agents/pixi.toml"), encoding="utf-8").read()
        self.assertNotIn("${", pixi)
        self.assertIn(
            "python3 -m agents_kit.memory_task --repo .. --policy "
            "../scripts/agents/memory-env-policy.json mcp",
            pixi,
        )
        self.assertNotIn("memory_task.py", pixi)
        self.assertIn("BASIC_MEMORY_FORCE_LOCAL = \"true\"", pixi)
        self.assertIn("BASIC_MEMORY_EXPLICIT_ROUTING = \"true\"", pixi)
        self.assertIn("BASIC_MEMORY_INDEX_CHANGES = \"false\"", pixi)
        self.assertIn("memory-reindex-search", pixi)
        self.assertIn("memory-version", pixi)
        probes = mcp_cfg.get("mcpServers", {})
        self.assertNotIn("--probe-mode", json.dumps(probes))
        self.assertNotIn("--probe-root", json.dumps(probes))



if __name__ == "__main__":
    unittest.main()
