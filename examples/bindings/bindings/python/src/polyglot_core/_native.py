from __future__ import annotations

import ctypes
import os
from pathlib import Path

_I32_MIN = -(2**31)
_I32_MAX = 2**31 - 1
_LIB = None


def _candidates():
    override = os.environ.get("POLYGLOT_CORE_LIB")
    if override:
        yield Path(override)
    package_dir = Path(__file__).resolve().parent
    yield package_dir / ".libs" / "libpolyglot_core.so"
    yield package_dir / "libpolyglot_core.so"
    root = Path(__file__).resolve().parents[4]
    build_root = root / ".polyorch" / "build" / "rust_core"
    if build_root.is_dir():
        for path in sorted(build_root.rglob("libpolyglot_core.*")):
            if path.suffix in {".so", ".dylib", ".dll"}:
                yield path


def _load():
    global _LIB
    if _LIB is not None:
        return _LIB
    for candidate in _candidates():
        if candidate.is_file():
            lib = ctypes.CDLL(str(candidate))
            lib.polyglot_core_abi_version.argtypes = []
            lib.polyglot_core_abi_version.restype = ctypes.c_uint32
            lib.polyglot_core_score.argtypes = [ctypes.c_char_p, ctypes.c_int32]
            lib.polyglot_core_score.restype = ctypes.c_uint32
            _LIB = lib
            return lib
    raise FileNotFoundError(
        "libpolyglot_core shared library not found; run "
        "`polyorch build target:rust_core` or set POLYGLOT_CORE_LIB"
    )


def abi_version() -> int:
    return int(_load().polyglot_core_abi_version())


def score(label: str | None, raw: int) -> int:
    if label is not None and not isinstance(label, str):
        raise TypeError("label must be a string or None")
    if isinstance(raw, bool) or not isinstance(raw, int):
        raise TypeError("raw must be an integer")
    if raw < _I32_MIN or raw > _I32_MAX:
        raise OverflowError("raw must fit in int32")
    encoded = None if label is None else label.encode("utf-8")
    if encoded is not None and b"\x00" in encoded:
        raise ValueError("label must not contain NUL")
    return int(_load().polyglot_core_score(encoded, raw))
