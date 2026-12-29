"""Python ctypes binding for the PolyOrch bindings example Rust core."""

from ._native import abi_version, score

ABI_VERSION = 1

__all__ = ["ABI_VERSION", "abi_version", "score"]
