from __future__ import annotations

import argparse

from . import abi_version, score


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="PolyOrch bindings Python example")
    parser.add_argument("label", nargs="?", default="polyglot")
    parser.add_argument("raw", nargs="?", type=int, default=150)
    args = parser.parse_args(argv)
    abi = abi_version()
    value = score(args.label, args.raw)
    print(f"polyglot_core: abi={abi} score={value}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
