#!/usr/bin/env python3
"""Four-face fake external plugin skeleton (environment)."""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import fake_plugin
sys.argv = [sys.argv[0], "environment"] + sys.argv[1:]
sys.exit(fake_plugin.main())
