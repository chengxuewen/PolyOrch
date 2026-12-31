#!/usr/bin/env python3
"""Forwarding shim for decision archive helpers re-homed to AgentsKit.

The mechanism lives in `tools/AgentsKit/agents_kit/decision_archive.py`; this
host path keeps the stable CLI/library import used by host gates.
"""
import argparse
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
KIT = ROOT / "tools" / "AgentsKit"
if str(KIT) not in sys.path:
    sys.path.insert(0, str(KIT))

from agents_kit.decision_archive import (  # noqa: E402,F401
    ACTIVE_REL,
    ARCHIVE_DIR_REL,
    INDEX_NAME,
    active_path,
    archive_dir,
    chunk_files,
    copy_decisions_archive,
    decision_files,
    parse_decisions_text,
    read_decisions_text,
    render_index,
    write_index,
)


def main(argv):
    ap = argparse.ArgumentParser(description="Decision archive index helper")
    ap.add_argument("--root", default=str(ROOT))
    ap.add_argument("--write-index", action="store_true")
    ap.add_argument("--check", action="store_true")
    args = ap.parse_args(argv)
    root = Path(args.root).resolve()
    if args.write_index:
        write_index(root)
        print("decisions_archive: wrote %s" % (archive_dir(root) / INDEX_NAME))
        return 0
    expected = render_index(root)
    actual_path = archive_dir(root) / INDEX_NAME
    if not actual_path.is_file():
        print("decisions_archive: FAIL index missing: %s" % actual_path)
        return 1
    if actual_path.read_text(encoding="utf-8") != expected:
        print("decisions_archive: FAIL index stale (run --write-index)")
        return 1
    print("decisions_archive: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
