#!/usr/bin/env python3
"""Behavior tests for the agent generator layer (scripts/agents).

Covers the silent-regression surfaces a repo-audit flagged (F3) and D236/E0-4:
  1. drift cycle: hand-edit a generated file/region -> check red -> sync repairs -> green
  2. idempotence: a second sync writes nothing (all generated outputs byte-identical)
  3. guard: refusing to write is impossible to force from normal use, proven via
     guard_canonical() returning True inside .agents/ and False outside
  4. MCP full-object rewrite: an injected ghost server -> check red -> sync removes -> green
  5. strict frontmatter (PIT-11) and absent /skill references are red
  6. full generation: fresh clone check without sync; drift in every generated surface or
     in .agents sources is red before sync; missing outputs/generators fail; local
     overlays are ignored; staged/pre-commit check is read-only and validates the index

Isolation: the generator derives ROOT from __file__, so each test builds a temp root
with copies of scripts/agents + scripts/check.sh + .agents + .opencode + generated root
files and runs the real CLIs there. No production code is modified. Runs under stdlib
unittest, zero deps.
"""

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SRC_AGENTS = os.path.join(REPO, "scripts", "agents")

GENERATED = ["AGENTS.md", "CONSTRAINTS.md", "SKILL.md", ".mcp.json",
             ".opencode/opencode.json", ".opencode/agents/code-reviewer.md"]


def _copy_tree(src, dst):
    if os.path.isdir(dst):
        shutil.rmtree(dst)
    shutil.copytree(src, dst, dirs_exist_ok=True,
                    ignore=shutil.ignore_patterns("__pycache__", ".npm-prefix",
                                                  ".pixi", ".lsp-prefix", "tmp",
                                                  "mcp.local.json"))


class GeneratorTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="polyorch-gen-")
        os.makedirs(os.path.join(self.tmp, "scripts"))
        _copy_tree(SRC_AGENTS, os.path.join(self.tmp, "scripts", "agents"))
        for rel in ("scripts/check.sh", "scripts/gate-memory-digest.sh",
                    "scripts/decisions_archive.py"):
            src = os.path.join(REPO, rel)
            dst = os.path.join(self.tmp, rel)
            shutil.copy2(src, dst)
        _copy_tree(os.path.join(REPO, "scripts", "lib"),
                   os.path.join(self.tmp, "scripts", "lib"))
        _copy_tree(os.path.join(REPO, "scripts", "hooks"),
                   os.path.join(self.tmp, "scripts", "hooks"))
        _copy_tree(os.path.join(REPO, ".agents"), os.path.join(self.tmp, ".agents"))
        _copy_tree(os.path.join(REPO, ".opencode"), os.path.join(self.tmp, ".opencode"))
        kit_src = os.path.join(REPO, "tools", "AgentsKit")
        kit_dst = os.path.join(self.tmp, "tools", "AgentsKit")
        os.makedirs(os.path.join(kit_dst, "scripts"))
        _copy_tree(os.path.join(kit_src, "agents_kit"), os.path.join(kit_dst, "agents_kit"))
        _copy_tree(os.path.join(kit_src, "packs", "mcp"), os.path.join(kit_dst, "packs", "mcp"))
        _copy_tree(os.path.join(kit_src, "templates"), os.path.join(kit_dst, "templates"))
        shutil.copy2(os.path.join(kit_src, "scripts", "dev.py"),
                     os.path.join(kit_dst, "scripts", "dev.py"))
        for rel in GENERATED + [".gitignore"]:
            shutil.copy2(os.path.join(REPO, rel), os.path.join(self.tmp, rel))
        # Rule/path checks scan the whole .agents tree against repository paths;
        # link the read-only repo surfaces not copied into the fixture.
        for rel in ("tests", "examples"):
            src = os.path.join(REPO, rel)
            dst = os.path.join(self.tmp, rel)
            if os.path.exists(src) and not os.path.exists(dst):
                os.symlink(src, dst)
        doc_src = os.path.join(REPO, "docs")
        doc_dst = os.path.join(self.tmp, "docs")
        if os.path.isdir(doc_src) and not os.path.exists(doc_dst):
            os.makedirs(doc_dst)
            for entry in os.listdir(doc_src):
                src = os.path.join(doc_src, entry)
                dst = os.path.join(doc_dst, entry)
                if entry == "governance":
                    os.makedirs(dst)
                    for sub in os.listdir(src):
                        sub_src = os.path.join(src, sub)
                        sub_dst = os.path.join(dst, sub)
                        if sub == "CONTEXT-BUDGET.md":
                            shutil.copy2(sub_src, sub_dst)
                        else:
                            os.symlink(sub_src, sub_dst)
                else:
                    os.symlink(src, dst)
        scripts_dir = os.path.join(self.tmp, "scripts")
        for entry in os.listdir(os.path.join(REPO, "scripts")):
            src = os.path.join(REPO, "scripts", entry)
            dst = os.path.join(scripts_dir, entry)
            if not os.path.exists(dst):
                os.symlink(src, dst)
        # git-backed checks (generated_tracked, inventory_lint) need the fixture
        # files in the index so tests can mutate them freely.
        self._git("init", "-q")
        self._git("add", "-A")

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def _env(self):
        # Temp fixtures have no git/pin record: the documented test-only
        # POLYORCH_AGENTSKIT_DEV override skips the in-repo pin comparison.
        env = dict(os.environ)
        env["POLYORCH_AGENTSKIT_DEV"] = os.path.join(
            self.tmp, "tools", "AgentsKit", "scripts", "dev.py")
        env.pop("POLYORCH_AGENTSKIT_ROOT", None)
        env.pop("POLYORCH_AGENTSKIT_STAGED_ROOT", None)
        return env

    def _cli(self, *args, **kw):
        kw.setdefault("env", self._env())
        return subprocess.run(
            [sys.executable, os.path.join(self.tmp, "scripts", "agents", "agents-cli.py"), *args],
            cwd=self.tmp, capture_output=True, text=True, **kw)

    def _git(self, *args):
        return subprocess.run(["git", "-c", "user.name=test", "-c", "user.email=t@example.com",
                               *args], cwd=self.tmp, capture_output=True, text=True)

    def _opencode(self):
        return os.path.join(self.tmp, ".opencode", "opencode.json")

    def _path(self, rel):
        return os.path.join(self.tmp, rel)

    def _read(self, rel):
        with open(self._path(rel), encoding="utf-8") as fh:
            return fh.read()

    def _write(self, rel, text):
        with open(self._path(rel), "w", encoding="utf-8") as fh:
            fh.write(text)

    def _snapshot(self):
        return {rel: self._read(rel) for rel in GENERATED}

    def _frontmatter(self, rel):
        lines = self._read(rel).splitlines()
        self.assertEqual(lines[0].strip(), "---", rel + " must start with YAML frontmatter")
        end = next(i for i in range(1, len(lines)) if lines[i].strip() == "---")
        fm = {}
        for line in lines[1:end]:
            if ":" in line:
                key, value = line.split(":", 1)
                fm[key.strip()] = value.strip()
        return fm

    def _fm_list(self, value):
        value = value.strip()
        if value.startswith("[") and value.endswith("]"):
            value = value[1:-1]
        return [part.strip().strip('"').strip("'") for part in value.split(",") if part.strip()]

    # 1. fresh clone + drift cycle ----------------------------------------
    def test_canonical_targets_and_mcp_schema(self):
        targets = json.loads(self._read(".agents/targets.json"))
        self.assertEqual(targets.get("schema"), 3)
        self.assertEqual(targets.get("source"), ".agents")
        self.assertEqual(targets.get("locale"), "en")
        self.assertEqual(targets.get("packs"), [])
        self.assertNotIn("targets", targets)
        self.assertNotIn("opencode_extra_mcp", targets)
        hosts = {host["kind"]: host for host in targets["hosts"]}
        self.assertEqual(hosts["opencode"]["label"], "opencode")
        self.assertEqual(hosts["opencode"]["file"], ".opencode/opencode.json")
        self.assertEqual(hosts["opencode"]["surfaces"], ["instructions", "mcp", "agents"])
        self.assertEqual(hosts["opencode"]["agents_target"], ".opencode/agents")
        self.assertEqual(hosts["mcp"]["label"], "project")
        self.assertEqual(hosts["mcp"]["file"], ".mcp.json")
        self.assertEqual(hosts["mcp"]["surfaces"], ["mcp"])
        self.assertIn(".troe/skills", targets["forbidden_paths"])
        memory_lint = targets["memory_lint"]
        self.assertEqual(memory_lint["profile"], "structured")
        self.assertEqual(
            set(memory_lint["allow_ids"]),
            {"D3", "D49", "PIT-84", "PIT-120", "PIT-199"},
        )
        skill_lint = targets["skill_lint"]
        self.assertEqual(skill_lint["profile"], "strict")
        self.assertEqual(skill_lint["triggers_file"], "TRIGGERS.md")
        self.assertEqual(skill_lint["triggers_severity"], "error")
        self.assertEqual(
            set(skill_lint["allow_commands"]),
            {"ponytail-audit", "ponytail-review", "review-hardcode"},
        )
        governance_lint = targets["governance_lint"]
        self.assertEqual(governance_lint["profile"], "strict")
        self.assertTrue(governance_lint["require_acceptance"])
        self.assertTrue(governance_lint.get("generated_tracked", False))
        for rel in ("AGENTS.md", "CONSTRAINTS.md", "SKILL.md", ".mcp.json",
                    ".opencode/opencode.json"):
            self.assertIn(rel, governance_lint["generated_paths"])
        root_docs = targets["root_docs"]
        self.assertEqual(root_docs["markers"], {
            "skills": "polyorch-skills",
            "memory": "agents-memory",
            "mcp": "agents-mcp",
        })
        self.assertEqual(root_docs["managed"], ["memory", "mcp"])
        self.assertEqual(root_docs["skills_summary"], "compact")
        self.assertEqual(root_docs["max_bytes"], 16384)
        inventory_lint = targets["inventory_lint"]
        self.assertEqual(inventory_lint["profile"], "strict")
        self.assertEqual(inventory_lint["structure"], {"file": "AGENTS.md", "section": "STRUCTURE"})
        self.assertEqual(inventory_lint["directories"][0]["root"], ".agents/rules")
        quota_lint = targets["quota_lint"]
        self.assertEqual(quota_lint["profile"], "strict")
        self.assertEqual(quota_lint["caps_file"], ".agents/rules/common/agents.md")
        self.assertEqual(quota_lint["mcp_file"], ".agents/mcp.json")
        self.assertEqual(quota_lint["teams_ignore"], ["routing.md"])
        budget_lint = targets["budget_lint"]
        self.assertEqual(budget_lint["profile"], "strict")
        self.assertEqual(budget_lint["instructions"]["max_total_bytes"], 65536)
        self.assertEqual(budget_lint["decisions"]["chunk_max_entries"], 64)
        self.assertEqual(budget_lint["docs"]["default_max_bytes"], 131072)
        self.assertEqual(
            budget_lint["inventory"]["path"], "docs/governance/CONTEXT-BUDGET.md"
        )
        rule_lint = targets["rule_lint"]
        self.assertEqual(rule_lint["profile"], "strict")
        self.assertEqual(rule_lint["mcp_router_rule"], "rules/common/tool-routing.md")
        for allow_id in ("PIT-81", "PIT-84", "PIT-85", "PIT-88", "PIT-98", "PIT-120"):
            self.assertIn(allow_id, rule_lint["allow_ids"])
        self.assertFalse(os.path.exists(self._path(".agents/agents/targets.json")),
                         "legacy targets file must be deleted")

        mcp = json.loads(self._read(".agents/mcp.json"))
        self.assertEqual(mcp.get("schema"), 2)
        self.assertNotIn("mcpServers", mcp)
        self.assertEqual(mcp.get("launcher"), "scripts/agents/mcp-launch.sh")
        servers = mcp["servers"]
        for name in ("local-codegraph", "local-playwright", "local-serena"):
            self.assertEqual(servers[name], {"enabled": True}, name)
        self.assertEqual(servers["local-mcap"], {"enabled": False})
        self.assertEqual(servers["websearch"], {
            "enabled": False,
            "type": "remote",
            "url": "https://websearch.opencode.ai",
        })

    def test_teams_frontmatter_and_generated_role_cards(self):
        role_dir = self._path(".agents/agents")
        roles = sorted(f[:-3] for f in os.listdir(role_dir) if f.endswith(".md"))
        self.assertEqual(len(roles), 6)
        for role in roles:
            with self.subTest(role=role):
                fm = self._frontmatter(".agents/agents/" + role + ".md")
                for key in ("name", "description", "mode", "tools", "model"):
                    self.assertIn(key, fm, role + " missing " + key)
        skills = {d for d in os.listdir(self._path(".agents/skills"))
                  if os.path.isfile(self._path(".agents/skills/" + d + "/SKILL.md"))}
        team_dir = self._path(".agents/teams")
        team_files = sorted(f for f in os.listdir(team_dir) if f.endswith(".md"))
        self.assertEqual(len(team_files), 3)
        generated_paths = json.loads(self._read(".agents/targets.json"))["governance_lint"]["generated_paths"]
        for role in roles:
            self.assertIn(".opencode/agents/" + role + ".md", generated_paths)
        for filename in team_files:
            with self.subTest(team=filename):
                fm = self._frontmatter(".agents/teams/" + filename)
                for key in ("name", "description", "mode", "lead", "members", "skills"):
                    self.assertIn(key, fm, filename + " missing " + key)
                self.assertEqual(fm["name"], filename[:-3])
                self.assertEqual(fm["mode"], "primary")
                members = self._fm_list(fm["members"])
                self.assertTrue(members)
                for member in members:
                    self.assertIn(member, roles, filename + " member " + member)
                self.assertIn(fm["lead"], roles)
                team_skills = self._fm_list(fm["skills"])
                self.assertTrue(team_skills)
                for skill in team_skills:
                    self.assertIn(skill, skills, filename + " skill " + skill)
                team_body = self._read(".agents/teams/" + filename)
                for bullet in re.findall(r"^- `([a-z0-9-]+)`", team_body, re.M):
                    self.assertIn(bullet, roles, filename + " member bullet " + bullet)

        self.assertEqual(self._git("init", "-q").returncode, 0)
        ignored = self._git("check-ignore", "-q", "--", ".opencode/agents/agent-infra.md")
        self.assertEqual(ignored.returncode, 1, ".opencode/agents role cards must not be ignored")
        self.assertEqual(self._cli("sync").returncode, 0)
        for role in roles:
            rel = ".opencode/agents/" + role + ".md"
            self.assertTrue(os.path.isfile(self._path(rel)), "missing generated role card: " + rel)
        card = self._read(".opencode/agents/code-reviewer.md")
        self.assertIn("Generated by agents-kit; do not hand-edit.", card)
        head = card.split("---", 2)[1]
        self.assertIn("permissions:", head)
        self.assertIn("action: edit", head)
        self.assertIn("action: shell", head)
        self.assertIn("effect: deny", head)

    def test_fresh_clone_check_without_sync(self):
        out = self._cli("check")
        self.assertEqual(out.returncode, 0, "fresh clone must check green:\n" + out.stdout)
        self.assertNotIn("TEMPLATE_DOC_DRIFT", out.stdout)

    def test_drift_then_sync_repairs(self):
        # baseline: green on the copied tree (no sync ran)
        self.assertEqual(self._cli("check").returncode, 0, "baseline must be clean")
        # hand-edit a generated field -> drift
        with open(self._opencode()) as fh:
            doc = json.load(fh)
        doc["mcp"]["ghost-drift"] = {"type": "local", "enabled": True, "command": ["true"]}
        with open(self._opencode(), "w") as fh:
            json.dump(doc, fh, indent=2)
        self.assertEqual(self._cli("check").returncode, 1, "drift must be red")
        # sync repairs
        self.assertEqual(self._cli("sync").returncode, 0)
        self.assertEqual(self._cli("check").returncode, 0, "sync must repair to green")
        with open(self._opencode()) as fh:
            self.assertNotIn("ghost-drift", json.load(fh)["mcp"])

    def test_planted_drift_in_each_generated_surface_is_red(self):
        digest = self._read("AGENTS.md")
        m = re.search(r"- (D[0-9]+): latest decision", digest)
        self.assertIsNotNone(m, "digest latest-D anchor missing")
        cur = m.group(1)
        prev = "D%d" % (int(cur[1:]) - 1)
        cases = [
            ("AGENTS.md", "| `skill-router` |", "| `skill-router` | drifted |", "TEMPLATE_DOC_DRIFT AGENTS.md"),
            ("AGENTS.md", "- %s: latest decision" % cur, "- %s: latest decision" % prev, "TEMPLATE_DOC_DRIFT AGENTS.md"),
            ("CONSTRAINTS.md", "gate-i18n,", "gate-i18n-drift,", "TEMPLATE_DOC_DRIFT CONSTRAINTS.md"),
            ("SKILL.md", "| `skill-router` |", "| `skill-router` | drifted |", "TEMPLATE_DOC_DRIFT SKILL.md"),
            (".mcp.json", '"local-codegraph": {', '"local-ghost": {', "MCP_DRIFT .mcp.json"),
            (".opencode/opencode.json", '"local-codegraph": {', '"ghost-server": {"type": "local", "enabled": true, "command": ["true"]}, "local-codegraph": {', "MCP_DRIFT .opencode/opencode.json"),
            (".opencode/agents/code-reviewer.md", "My acceptance:", "My acceptance: drifted", "ADAPTER_DRIFT .opencode/agents/code-reviewer.md"),
        ]
        for rel, find, replace, expect in cases:
            with self.subTest(rel=rel, expect=expect):
                original = self._read(rel)
                self.assertEqual(original.count(find), 1, "fixture anchor must be unique")
                self._write(rel, original.replace(find, replace, 1))
                out = self._cli("check")
                self.assertEqual(out.returncode, 1, "planted drift must be red:\n" + out.stdout)
                self.assertIn(expect, out.stdout)
                self.assertEqual(self._cli("sync").returncode, 0)
                self.assertEqual(self._cli("check").returncode, 0, "sync must repair")
                self._write(rel, original)

    def test_source_drift_fails_before_sync(self):
        skill = ".agents/skills/skill-router/SKILL.md"
        original = self._read(skill)
        broken = original.replace('description: "', 'description: "Drift test. ', 1)
        self.assertNotEqual(broken, original)
        self._write(skill, broken)
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "source drift must be red before sync:\n" + out.stdout)
        self.assertIn("TEMPLATE_DOC_DRIFT AGENTS.md", out.stdout)
        self.assertIn("TEMPLATE_DOC_DRIFT SKILL.md", out.stdout)
        self.assertEqual(self._cli("sync").returncode, 0)
        self.assertEqual(self._cli("check").returncode, 0)
        self._write(skill, original)

    # 2. idempotence -------------------------------------------------------
    def test_sync_is_idempotent(self):
        before = self._snapshot()
        self.assertEqual(self._cli("sync").returncode, 0)
        after = self._snapshot()
        self.assertEqual(before, after, "sync on a fresh clone must not change outputs")
        self.assertEqual(self._cli("sync").returncode, 0)
        self.assertEqual(after, self._snapshot(), "second sync must not change any file")
        self.assertEqual(self._cli("check").returncode, 0)

    # 3. final thin host agent layer --------------------------------------
    def test_host_agent_layer_is_thin_forwarding_and_data_only(self):
        for retired in (
            "agent_common.py", "hubs-links.py", "skills-links.py", "agent-lint.py",
            "rule-ref-lint.py", "gate-mcp.py", "check-generated-tracked.py",
            "check-inventory.py", "check-quotas.py", "context-budget-check.py",
            "memory_descriptor.py", "memory_task.py", "mcp_cli.py", "mcp_probe.py",
            "mcp-serve.mjs", "serena-launch.sh", "memory_task.py",
        ):
            self.assertFalse(os.path.exists(os.path.join(SRC_AGENTS, retired)), retired)
        for kept in (
            "agents-cli.py", "check-manifest.py", "mcp-launch.py", "mcp-launch.sh",
            "mcp-launch.cmd", "mcp-servers.json", "memory-env-policy.json",
            "test_agents.py", "test_mcp_usage_cli.py", "test_memory_mcp.py",
            "test_memory_mcp_probe.py",
        ):
            self.assertTrue(os.path.exists(os.path.join(SRC_AGENTS, kept)), kept)

    # 4. MCP full-object rewrite ------------------------------------------
    def test_ghost_server_removed_by_rewrite(self):
        self.assertEqual(self._cli("check").returncode, 0)
        with open(self._opencode()) as fh:
            doc = json.load(fh)
        doc["mcp"]["ghost-server"] = {"type": "local", "enabled": True, "command": ["true"]}
        with open(self._opencode(), "w") as fh:
            json.dump(doc, fh, indent=2)
        self.assertEqual(self._cli("check").returncode, 1, "ghost server must be red")
        self._cli("sync")
        with open(self._opencode()) as fh:
            mcp = json.load(fh)["mcp"]
        self.assertNotIn("ghost-server", mcp, "full rewrite must drop the ghost")
        self.assertEqual(self._cli("check").returncode, 0)
        # disabled entries are omitted from generated output
        self.assertNotIn("websearch", mcp)

    # 5. strict frontmatter (PIT-11) --------------------------------------
    # A strict YAML reader (the host) drops a skill whose double-quoted value carries an
    # invalid escape; the lenient regex used to pass it, so the gate was green while the
    # host silently skipped the skill.
    def test_invalid_escape_in_frontmatter_is_red(self):
        skill = os.path.join(self.tmp, ".agents", "skills", "skill-router", "SKILL.md")
        with open(skill, encoding="utf-8") as fh:
            original = fh.read()
        # A backslash before an ordinary letter is an invalid YAML double-quoted escape --
        # the shape that shipped in PIT-11 (a Windows-style separator inside a trigger phrase).
        # Escapes like \b or \n are valid, so the letter must be one YAML does not define.
        broken = original.replace('description: "', 'description: "a \\q path ', 1)
        self.assertNotEqual(broken, original, "fixture must have changed the file")
        with open(skill, "w", encoding="utf-8") as fh:
            fh.write(broken)
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "invalid escape must be red:\n" + out.stdout)
        self.assertIn("invalid escape", out.stdout)
        with open(skill, "w", encoding="utf-8") as fh:
            fh.write(original)
        self.assertEqual(self._cli("check").returncode, 0, "restored tree must be green")

    # 6. absent /skill command reference --------------------------------
    def test_absent_skill_command_is_red(self):
        skill = os.path.join(self.tmp, ".agents", "skills", "skill-router", "SKILL.md")
        with open(skill, encoding="utf-8") as fh:
            original = fh.read()
        broken = original.replace("| **Implementation** |", "| **Ghost** | \"x\" | `/ghost-skill` |\n| **Implementation** |", 1)
        self.assertNotEqual(broken, original, "fixture must have changed the file")
        with open(skill, "w", encoding="utf-8") as fh:
            fh.write(broken)
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "absent skill command must be red:\n" + out.stdout)
        self.assertIn("references absent skill command `/ghost-skill`", out.stdout)
        with open(skill, "w", encoding="utf-8") as fh:
            fh.write(original)
        self.assertEqual(self._cli("check").returncode, 0, "restored tree must be green")

    # 7. missing outputs and missing generators ---------------------------
    def test_missing_generated_output_is_red(self):
        for rel in GENERATED:
            with self.subTest(rel=rel):
                original = self._read(rel)
                os.remove(self._path(rel))
                out = self._cli("check")
                self.assertEqual(out.returncode, 1, "missing %s must be red" % rel)
                self._write(rel, original)
                self.assertEqual(self._cli("check").returncode, 0)

    def test_missing_delegate_generator_is_red(self):
        dev = os.path.join(self.tmp, "tools", "AgentsKit", "scripts", "dev.py")
        os.rename(dev, dev + ".off")
        try:
            out = self._cli("check")
            self.assertEqual(out.returncode, 1, "missing AgentsKit dev helper must fail")
            self.assertIn("missing required AgentsKit", out.stdout)
        finally:
            os.rename(dev + ".off", dev)
        self.assertEqual(self._cli("check").returncode, 0)

    def test_cli_help_noargs_unknown_contract(self):
        help_out = self._cli("-h")
        self.assertEqual(help_out.returncode, 0)
        self.assertIn("Subcommands: sync", help_out.stdout)
        noargs = self._cli()
        self.assertEqual(noargs.returncode, 0)
        self.assertIn("Subcommands: sync", noargs.stdout)
        unknown = self._cli("bogus")
        self.assertEqual(unknown.returncode, 2, "unknown subcommand must exit 2")
        self.assertIn("Subcommands: sync", unknown.stderr)

    def test_agentskit_check_output_is_forwarded_shape(self):
        out = self._cli("check")
        self.assertEqual(out.returncode, 0, out.stdout)
        self.assertNotIn("== agents-kit:", out.stdout,
                         "duplicate host JSON re-emit must be gone")
        self.assertRegex(out.stdout, r"(?m)^\[(error|warning)\] [A-Z0-9_]+ .+: ")

    def test_generated_tracked_detects_untracked_missing_ignored(self):
        rel = ".opencode/agents/release-captain.md"
        self.assertEqual(self._cli("check").returncode, 0)
        self.assertEqual(self._git("rm", "--cached", "-q", rel).returncode, 0)
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "untracked role card must be red:\n" + out.stdout)
        self.assertIn("GENERATED_TRACKED_UNTRACKED", out.stdout)
        self.assertIn(rel, out.stdout)
        self.assertEqual(self._git("add", rel).returncode, 0)
        original = self._read(rel)
        os.remove(self._path(rel))
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "missing role card must be red:\n" + out.stdout)
        self.assertIn("GENERATED_TRACKED_MISSING", out.stdout)
        self._write(rel, original)
        self.assertEqual(self._git("rm", "--cached", "-q", rel).returncode, 0)
        gi = self._read(".gitignore")
        self._write(".gitignore", gi + "\n" + rel + "\n")
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "ignored role card must be red:\n" + out.stdout)
        self.assertIn("GENERATED_TRACKED_IGNORED", out.stdout)
        self._write(".gitignore", gi)
        self.assertEqual(self._git("add", rel).returncode, 0)
        self.assertEqual(self._cli("check").returncode, 0, "restored tree must be green")

    def test_generated_tracked_unavailable_without_git(self):
        shutil.rmtree(self._path(".git"))
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "missing git worktree must be red:\n" + out.stdout)
        self.assertIn("GENERATED_TRACKED_UNAVAILABLE", out.stdout)

    # 8. local overlay is ignored ----------------------------------------
    def test_local_overlay_is_ignored(self):
        before = self._snapshot()
        self._write(".agents/mcp.local.json", json.dumps({
            "schema": 2,
            "servers": {
                "local-secret": {"command": "secret-tool", "args": ["--token", "s3cr3t"]}
            }
        }, indent=2))
        self.assertEqual(self._cli("check").returncode, 0, "overlay must not affect check")
        self.assertEqual(self._cli("sync").returncode, 0)
        self.assertEqual(before, self._snapshot(), "overlay must not affect generated base")
        self.assertNotIn("local-secret", self._read(".mcp.json"))
        self.assertNotIn("local-secret", self._read(".opencode/opencode.json"))

    def test_deeper_skill_checks_are_red(self):
        skill = os.path.join(self.tmp, ".agents", "skills", "skill-router", "SKILL.md")
        with open(skill, encoding="utf-8") as fh:
            original = fh.read()
        broken = original + "\nSee @missing-asset.md for details.\n"
        with open(skill, "w", encoding="utf-8") as fh:
            fh.write(broken)
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "dangling @ref must be red:\n" + out.stdout)
        self.assertIn("dangling @reference", out.stdout)
        with open(skill, "w", encoding="utf-8") as fh:
            fh.write(original)
        self.assertEqual(self._cli("check").returncode, 0, "restored tree must be green")

    def test_skill_trigger_matrix_errors_are_red(self):
        rel = ".agents/skills/TRIGGERS.md"
        original = self._read(rel)
        broken = original.replace("| `skill-router` |", "| `ghost-skill` |", 1)
        self.assertNotEqual(broken, original, "fixture must have changed the file")
        self._write(rel, broken)
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "trigger matrix errors must be red:\n" + out.stdout)
        self.assertIn("SKILL_TRIGGER_OWNER_UNKNOWN", out.stdout)
        self.assertIn("SKILL_TRIGGER_UNROUTED", out.stdout)
        self._write(rel, original)
        self.assertEqual(self._cli("check").returncode, 0, "restored tree must be green")

    def test_role_team_governance_lint_is_red(self):
        role = ".agents/agents/code-reviewer.md"
        team = ".agents/teams/delivery-review.md"
        role_orig = self._read(role)
        team_orig = self._read(team)
        self._write(role, role_orig.replace("My acceptance:", "Acceptance:", 1))
        self._write(
            team,
            team_orig.replace(
                "members: [code-reviewer, evidence-critic]",
                "members: [code-reviewer, ghost-role]",
                1,
            ),
        )
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "governance lint errors must be red:\n" + out.stdout)
        self.assertIn("ROLE_ACCEPTANCE_MISSING", out.stdout)
        self.assertIn("TEAM_ROLE_MISSING", out.stdout)
        self._write(role, role_orig)
        self._write(team, team_orig)
        self.assertEqual(self._cli("check").returncode, 0, "restored tree must be green")

    def test_memory_lint_parity_and_planted_dangling_is_red(self):
        status_rel = ".agents/memorys/status.md"
        original = self._read(status_rel)
        self._write(status_rel, original + "\n\nSee D999999.\n")
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "dangling memory reference must be red:\n" + out.stdout)
        self.assertIn("MEMORY_DANGLING_REFERENCE", out.stdout)
        self._write(status_rel, original)
        self.assertEqual(self._cli("check").returncode, 0, "restored tree must be green")

    def test_rule_reference_and_mcp_router_lock_are_red(self):
        rule_rel = ".agents/rules/common/security.md"
        original = self._read(rule_rel)
        self._write(rule_rel, original + "\nSee PIT-999 and `scripts/missing-p23.sh`.\n")
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "missing rule ref/path must be red:\n" + out.stdout)
        self.assertIn("RULE_REFERENCE_MISSING", out.stdout)
        self.assertIn("RULE_PATH_MISSING", out.stdout)
        self._write(rule_rel, original)
        router_rel = ".agents/rules/common/tool-routing.md"
        router_original = self._read(router_rel)
        broken = router_original.replace("local-playwright", "local-ghost-server")
        self.assertNotEqual(broken, router_original, "fixture must have changed the router rule")
        self._write(router_rel, broken)
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "router lock errors must be red:\n" + out.stdout)
        self.assertIn("RULE_MCP_SERVER_UNKNOWN", out.stdout)
        self.assertIn("RULE_MCP_SERVER_UNROUTED", out.stdout)
        self._write(router_rel, router_original)
        self.assertEqual(self._cli("check").returncode, 0, "restored tree must be green")

    def test_root_docs_ownership_budget_and_memory_digest_parity(self):
        agents_rel = "AGENTS.md"
        original = self._read(agents_rel)
        # polyorch-memory is rendered by repo_templates and checked by upstream drift;
        # it is not a root_docs managed marker region.
        digest_gate = os.path.join(self.tmp, "scripts", "gate-memory-digest.sh")
        env = self._env()
        ok = subprocess.run(
            ["bash", digest_gate], cwd=self.tmp, capture_output=True, text=True, env=env
        )
        self.assertEqual(ok.returncode, 0, ok.stdout + ok.stderr)
        begin = original.index("<!-- BEGIN:polyorch-memory -->")
        end = original.index("<!-- END:polyorch-memory -->", begin)
        region = original[begin:end]
        broken = original[:begin] + region.replace("- D", "- D0 ", 1) + original[end:]
        self.assertNotEqual(broken, original)
        self._write(agents_rel, broken)
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "stale project digest must be red:\n" + out.stdout)
        self.assertIn("TEMPLATE_DOC_DRIFT AGENTS.md", out.stdout)
        self.assertNotIn("DRIFT_MARKER_CONTENT", out.stdout,
                         "polyorch-memory is owned by repo_templates, not root_docs managed markers")
        bad = subprocess.run(
            ["bash", digest_gate], cwd=self.tmp, capture_output=True, text=True, env=env
        )
        self.assertNotEqual(bad.returncode, 0, "gate-memory-digest must red stale digest")
        self._write(agents_rel, original)
        self.assertEqual(self._cli("check").returncode, 0)
        # polyorch-skills is rendered by repo_templates and checked by upstream drift.
        skill_begin = original.index("<!-- BEGIN:polyorch-skills -->")
        skill_end = original.index("<!-- END:polyorch-skills -->", skill_begin)
        stale_skills = (
            original[:skill_end] + "\nstale project skill row\n" + original[skill_end:]
        )
        self._write(agents_rel, stale_skills)
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "stale project skills region must be red:\n" + out.stdout)
        self.assertIn("TEMPLATE_DOC_DRIFT AGENTS.md", out.stdout)
        self.assertNotIn("DRIFT_MARKER_CONTENT", out.stdout,
                         "polyorch-skills is owned by repo_templates, not root_docs managed markers")
        self._write(agents_rel, original)
        self.assertEqual(self._cli("check").returncode, 0)
        # Managed upstream marker regions remain drift-checked.
        stale_upstream = original.replace(
            "### MCP Server Guidance", "### MCP Server Guidance\nstale probe", 1
        )
        self.assertNotEqual(stale_upstream, original)
        self._write(agents_rel, stale_upstream)
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "stale upstream marker must be red:\n" + out.stdout)
        self.assertIn("DRIFT_MARKER_CONTENT", out.stdout)
        self._write(agents_rel, original)
        self.assertEqual(self._cli("check").returncode, 0)
        # Per-document root_docs.max_bytes budget matches the host 16 KiB cap.
        padded = original + "\n" + ("x" * 1024) + "\n"
        self._write(agents_rel, padded)
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "over-budget AGENTS.md must be red:\n" + out.stdout)
        self.assertIn("ROOT_DOC_BUDGET_EXCEEDED", out.stdout)
        self.assertIn("AGENTS.md", out.stdout)
        self._write(agents_rel, original)
        self.assertEqual(self._cli("check").returncode, 0)

    def test_inventory_and_quota_lint_are_red(self):
        readme_rel = ".agents/rules/README.md"
        readme = self._read(readme_rel)
        self.assertIn("security.md", readme)
        self._write(readme_rel, readme.replace("security.md", "renamed.md"))
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "rules README drift must be red:\n" + out.stdout)
        self.assertIn("INVENTORY_OMITS_FILE", out.stdout)
        self._write(readme_rel, readme)
        self.assertEqual(self._cli("check").returncode, 0)
        caps_rel = ".agents/rules/common/agents.md"
        caps = self._read(caps_rel)
        self.assertIn("| role files | 6 |", caps)
        self._write(caps_rel, caps.replace("| role files | 6 |", "| role files | 1 |", 1))
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "quota over-cap must be red:\n" + out.stdout)
        self.assertIn("QUOTA_ROLES_EXCEEDED", out.stdout)
        self._write(caps_rel, caps)
        self.assertEqual(self._cli("check").returncode, 0)

    def test_budget_inventory_and_docs_are_red(self):
        inventory = "docs/governance/CONTEXT-BUDGET.md"
        original_inventory = self._read(inventory)
        self._write(inventory, "stale\n")
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "stale inventory must be red:\n" + out.stdout)
        self.assertIn("BUDGET_INVENTORY_STALE", out.stdout)
        self.assertEqual(self._cli("sync").returncode, 0)
        self.assertEqual(self._read(inventory), original_inventory)
        self.assertEqual(self._cli("check").returncode, 0)
        oversize = "docs/oversize-test.md"
        self._write(oversize, "x" * 131073)
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "oversized doc must be red:\n" + out.stdout)
        self.assertIn("BUDGET_DOC_EXCEEDED", out.stdout)
        os.unlink(self._path(oversize))
        self.assertEqual(self._cli("check").returncode, 0)
        status_rel = ".agents/memorys/status.md"
        status_original = self._read(status_rel)
        self._write(status_rel, "x" * 8001)
        out = self._cli("check")
        self.assertEqual(out.returncode, 1, "oversized status must be red:\n" + out.stdout)
        self.assertIn("BUDGET_FILE_EXCEEDED", out.stdout)
        self._write(status_rel, status_original)
        self.assertEqual(self._cli("check").returncode, 0)

    def test_manifest_and_gitignore_truthful(self):
        cfg = json.loads(self._read(".agents/targets.json"))
        self.assertEqual(cfg.get("schema"), 3)
        self.assertNotIn("targets", cfg)
        self.assertFalse(os.path.exists(self._path(".agents/agents/targets.json")))
        gi = self._read(".gitignore")
        self.assertNotIn("\n/.mcp.json\n", "\n" + gi)
        self.assertIn(".agents/mcp.local.json", gi)

    # 9. pre-commit checks index without rewriting worktree --------------
    def test_agents_tmp_scratch_markdown_links_are_not_ruled(self):
        os.makedirs(self._path(".agents/tmp/sdd"), exist_ok=True)
        self._write(".agents/tmp/sdd/plan.md", "# Scratch\n\nSee [missing](gone.md).\n")
        out = self._cli("check")
        self.assertEqual(out.returncode, 0,
                         "gitignored .agents/tmp scratch must not fail rules gate:\n" + out.stdout)

    def test_precommit_is_read_only_and_checks_index(self):
        self.assertEqual(self._git("init", "-q").returncode, 0)
        self.assertEqual(self._git("add", "-A").returncode, 0)
        staged = self._cli("check", "--staged")
        self.assertEqual(staged.returncode, 0, "clean index must pass:\n" + staged.stdout)
        hook = subprocess.run(["sh", os.path.join(self.tmp, "scripts", "hooks", "pre-commit")],
                              cwd=self.tmp, capture_output=True, text=True, env=self._env())
        self.assertEqual(hook.returncode, 0, "clean tree pre-commit must pass:\n" + hook.stdout)
        # stage a hand-edit in a generated file: hook must fail and must not rewrite worktree
        original = self._read("CONSTRAINTS.md")
        broken = original.replace("gate-i18n,", "gate-i18n-edit,", 1)
        self.assertNotEqual(broken, original)
        self._write("CONSTRAINTS.md", broken)
        self.assertEqual(self._git("add", "CONSTRAINTS.md").returncode, 0)
        staged = self._cli("check", "--staged")
        self.assertEqual(staged.returncode, 1, "staged drift must be red:\n" + staged.stdout)
        hook = subprocess.run(["sh", os.path.join(self.tmp, "scripts", "hooks", "pre-commit")],
                              cwd=self.tmp, capture_output=True, text=True, env=self._env())
        self.assertNotEqual(hook.returncode, 0, "staged drift must fail pre-commit")
        self.assertEqual(self._read("CONSTRAINTS.md"), broken,
                         "pre-commit must not rewrite the worktree")
        status = self._git("status", "--short", "--", "CONSTRAINTS.md").stdout
        self.assertTrue(status.strip(), "drifted CONSTRAINTS.md must remain changed in index")
        self.assertIn("CONSTRAINTS.md", status)
        # staging the synced output restores green
        self._write("CONSTRAINTS.md", original)
        self.assertEqual(self._git("add", "CONSTRAINTS.md").returncode, 0)
        self.assertEqual(self._cli("check", "--staged").returncode, 0)

    def test_staged_snapshot_uses_real_agentskit_and_detects_role_drift(self):
        self.assertEqual(self._git("init", "-q").returncode, 0)
        self.assertEqual(self._git("add", "-A").returncode, 0)
        # A real staged snapshot carries only the gitlink for tools/AgentsKit, not its payload.
        self.assertEqual(self._git("rm", "-r", "--cached", "-q", "tools/AgentsKit").returncode, 0)
        out = self._cli("check", "--staged")
        self.assertEqual(out.returncode, 0,
                         "snapshot without AgentsKit payload must use real checkout:\n" + out.stdout)
        original = self._read(".opencode/agents/code-reviewer.md")
        broken = original.replace("My acceptance:", "My acceptance: drifted", 1)
        self._write(".opencode/agents/code-reviewer.md", broken)
        self.assertEqual(self._git("add", ".opencode/agents/code-reviewer.md").returncode, 0)
        out = self._cli("check", "--staged")
        self.assertEqual(out.returncode, 1, "staged role card drift must be red:\n" + out.stdout)
        self.assertIn("ADAPTER_DRIFT", out.stdout)
        self.assertEqual(self._read(".opencode/agents/code-reviewer.md"), broken,
                         "staged check must not rewrite the worktree")
        self._write(".opencode/agents/code-reviewer.md", original)
        self.assertEqual(self._git("add", ".opencode/agents/code-reviewer.md").returncode, 0)
        self.assertEqual(self._cli("check", "--staged").returncode, 0)


class GuardContractTest(unittest.TestCase):
    """P1-1 guard contract: offline read fail-closed, strict pin check, overrides."""

    def setUp(self):
        import importlib.util
        self.tmp = tempfile.mkdtemp(prefix="polyorch-guard-")
        agents_dir = os.path.join(self.tmp, "scripts", "agents")
        os.makedirs(agents_dir)
        cli_src = os.path.join(REPO, "scripts", "agents", "agents-cli.py")
        self.cli = os.path.join(agents_dir, "agents-cli.py")
        shutil.copy2(cli_src, self.cli)
        self.kit = os.path.join(self.tmp, "tools", "AgentsKit")
        os.makedirs(os.path.join(self.kit, "scripts"))
        self.dev = os.path.join(self.kit, "scripts", "dev.py")
        self._write(self.dev, "print('dev')\n")
        self._git("init", "-q")
        self._git("add", "-A")
        self._git("-c", "user.name=t", "-c", "user.email=t@example.com",
                  "commit", "-q", "-m", "init")
        self.head = self._git("rev-parse", "HEAD").stdout.strip()
        self.status = os.path.join(self.tmp, "docs", "governance", "agentskit-status.json")
        os.makedirs(os.path.dirname(self.status))
        self._write(self.status, json.dumps({"pin": self.head}))
        spec = importlib.util.spec_from_file_location("agents_cli_guard", self.cli)
        self.mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(self.mod)

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def _git(self, *args):
        return subprocess.run(["git", "-C", self.tmp, *args],
                              capture_output=True, text=True)

    def _write(self, path, text):
        with open(path, "w", encoding="utf-8") as fh:
            fh.write(text)

    def _env(self, **extra):
        env = {k: v for k, v in os.environ.items()
               if not k.startswith(("POLYORCH_AGENTSKIT_", "AGENTS_KIT_FORBID_DEV"))}
        env.update(extra)
        return env

    def test_pin_matching_and_mismatch_fail_closed(self):
        from unittest import mock
        with mock.patch.dict(os.environ, self._env(), clear=True):
            self.assertEqual(self.mod._pin_check(), (True, ""))
            self._write(self.status, json.dumps({"pin": "0" * 40}))
            ok, msg = self.mod._pin_check()
            self.assertFalse(ok)
            self.assertIn("pin mismatch", msg)
            self.assertEqual(self.mod._guard("check", []), 1)
            self.assertEqual(self.mod._guard("check", ["--fetch"]), 2)

    def test_missing_marker_read_fails_closed_without_write(self):
        from unittest import mock
        os.rename(self.dev, self.dev + ".off")
        with mock.patch.dict(os.environ, self._env(), clear=True):
            ok, msg = self.mod._pin_check()
            self.assertFalse(ok)
            self.assertIn("missing required AgentsKit", msg)
            self.assertIn("git submodule update --init --recursive", msg)
            self.assertEqual(self.mod._guard("check", []), 1)
            self.assertEqual(self.mod._guard("status", []), 1)
        self.assertFalse(os.path.exists(self.dev), "read guard must not create marker")

    def test_dev_override_test_only_and_forbid_switch(self):
        from unittest import mock
        with mock.patch.dict(os.environ, self._env(
                POLYORCH_AGENTSKIT_DEV=self.dev), clear=True):
            self.assertEqual(self.mod._pin_check(), (True, ""))
        with mock.patch.dict(os.environ, self._env(
                POLYORCH_AGENTSKIT_DEV=self.dev, AGENTS_KIT_FORBID_DEV="1"), clear=True):
            ok, msg = self.mod._pin_check()
            self.assertFalse(ok)
            self.assertIn("refused", msg)

    def test_help_and_noargs_are_offline_even_without_submodule(self):
        from unittest import mock
        os.rename(self.dev, self.dev + ".off")
        with mock.patch.dict(os.environ, self._env(), clear=True):
            for args in (["-h"], ["--help"], []):
                proc = subprocess.run([sys.executable, self.cli, *args],
                                      cwd=self.tmp, capture_output=True, text=True)
                self.assertEqual(proc.returncode, 0, proc.stderr)
                self.assertIn("Subcommands: sync", proc.stdout)
        self.assertFalse(os.path.exists(self.dev), "help must not initialize submodule")

    def test_staged_transport_root_is_strict_pin_checked(self):
        from unittest import mock
        with mock.patch.dict(os.environ, self._env(
                POLYORCH_AGENTSKIT_STAGED_ROOT=self.tmp), clear=True):
            self.assertEqual(self.mod._pin_check(), (True, ""))
            self._write(self.status, json.dumps({"pin": "f" * 40}))
            ok, msg = self.mod._pin_check()
            self.assertFalse(ok)
            self.assertIn("pin mismatch", msg)

    def test_write_auto_init_and_fetch_use_git_submodule_update(self):
        from unittest import mock
        bindir = os.path.join(self.tmp, "fakebin")
        os.makedirs(bindir)
        log = os.path.join(self.tmp, "git.log")
        git_shim = os.path.join(bindir, "git")
        self._write(git_shim, "#!/bin/sh\necho \"$@\" >> %s\n"
                                "if [ \"$1 $2 $3 $4\" = \"-C %s rev-parse HEAD\" ]; then echo %s; fi\n"
                    % (log, self.kit, self.head))
        os.chmod(git_shim, 0o755)
        base_env = self._env(PATH=bindir + os.pathsep + os.environ.get("PATH", ""))
        # missing marker + write -> attempts submodule update (no --force)
        os.rename(self.dev, self.dev + ".off")
        with mock.patch.dict(os.environ, base_env, clear=True):
            self.assertEqual(self.mod._guard("sync", []), 1)
        with open(log, encoding="utf-8") as fh:
            calls = fh.read().splitlines()
        self.assertTrue(any("submodule update --init --recursive" in c for c in calls), calls)
        self.assertFalse(any("--force" in c for c in calls), calls)
        self.assertFalse(os.path.exists(self.dev), "fake git does not create marker")
        # marker present but pin mismatch + --fetch -> forced update
        os.rename(self.dev + ".off", self.dev)
        self._write(self.status, json.dumps({"pin": "a" * 40}))
        os.remove(log)
        with mock.patch.dict(os.environ, base_env, clear=True):
            self.assertEqual(self.mod._guard("sync", ["--fetch"]), 1)
        with open(log, encoding="utf-8") as fh:
            calls = fh.read().splitlines()
        self.assertTrue(any("--force" in c for c in calls), calls)


if __name__ == "__main__":
    unittest.main(verbosity=2)
