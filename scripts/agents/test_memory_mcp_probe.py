#!/usr/bin/env python3
"""Optional real-engine memory probe test (visible SKIP when unprovisioned).

Required deterministic coverage lives in test_memory_mcp.py; this optional lane runs the
real basic-memory MCP through the Node/Pixi launcher chain and also checks probe validator
negative fixtures without needing the engine.
"""

from __future__ import annotations

import importlib.util
import os
import subprocess
import sys
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
KIT = os.path.join(ROOT, "tools", "AgentsKit")
if HERE not in sys.path:
    sys.path.insert(0, HERE)
if KIT not in sys.path:
    sys.path.insert(0, KIT)
from agents_kit.mcp import probe as upstream_probe  # noqa: E402




class MemoryProbeOptionalTest(unittest.TestCase):
    def test_fake_server_validator_negative_fixtures(self):
        good = [
            {"name": name, "annotations": {"readOnlyHint": True}}
            for name in sorted(upstream_probe.EXPECTED_MEMORY_TOOLS)
        ]
        with self.assertRaises(upstream_probe.ProbeError):
            upstream_probe.validate_memory_tools(good + [{"name": "bm_extra", "annotations": {"readOnlyHint": True}}])
        with self.assertRaises(upstream_probe.ProbeError):
            upstream_probe.validate_memory_tools([dict(item, annotations={}) for item in good])
        with self.assertRaises(upstream_probe.ProbeError):
            upstream_probe.validate_memory_tools([dict(good[0], name="bm_write")] + good[1:])

    def test_real_memory_probe_when_provisioned(self):
        binary = os.path.join(ROOT, ".agents", ".pixi", "envs", "default", "bin", "basic-memory")
        if not os.access(binary, os.X_OK):
            print("PROBE SKIP: basic-memory not provisioned (optional lane)")
            return
        env = dict(os.environ)
        env["PYTHONPATH"] = os.path.join(ROOT, "tools", "AgentsKit")
        desc = subprocess.run(
            [
                sys.executable, "-m", "agents_kit.memory_policy",
                "--repo", ROOT,
                "--policy", os.path.join(HERE, "memory-env-policy.json"),
                "--server",
            ],
            cwd=ROOT, capture_output=True, text=True, env=env,
        )
        self.assertEqual(desc.returncode, 0, desc.stderr)
        server = desc.stdout.strip()
        proc = subprocess.run(
            [
                sys.executable, "-m", "agents_kit.mcp.probe",
                "--repo", ROOT,
                "--memory-policy", os.path.join(HERE, "memory-env-policy.json"),
                "--server", server,
            ],
            cwd=ROOT, env=env, capture_output=True, text=True, timeout=180,
        )
        if proc.returncode == 3:
            print("PROBE SKIP:", (proc.stdout + proc.stderr).strip())
            return
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertIn("PROBE OK: memory", proc.stdout)


if __name__ == "__main__":
    unittest.main()
