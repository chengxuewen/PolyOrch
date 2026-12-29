import pytest

from polyglot_core import ABI_VERSION, abi_version, score


def test_abi_version():
    assert ABI_VERSION == 1
    assert abi_version() == 1


def test_deterministic_score_and_clamp():
    assert score("polyglot", 150) == 2966450979
    assert score("polyglot", 50) == 2966450929
    assert score("polyglot", -5) == 2966450879


def test_null_and_empty_labels_are_equivalent():
    assert score(None, -5) == score("", -5) == 2166136261


def test_utf8_label():
    assert score("café", 150) == 2821410989


def test_invalid_inputs():
    with pytest.raises(ValueError):
        score("bad\x00label", 0)
    with pytest.raises(TypeError):
        score("polyglot", 1.5)
    with pytest.raises(OverflowError):
        score("polyglot", 2**31)
