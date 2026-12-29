from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src"))

from polyglot_core import abi_version, score  # noqa: E402


def main() -> int:
    abi = abi_version()
    value = score("polyglot", 150)
    if abi != 1 or value != 2966450979:
        raise SystemExit("python_binding: assertion failed")
    if score("", -5) != 2166136261 or score(None, -5) != 2166136261:
        raise SystemExit("python_binding: empty/null assertion failed")
    if score("café", 150) != 2821410989:
        raise SystemExit("python_binding: utf8 assertion failed")
    print(f"polyglot_core: abi={abi} score={value}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
