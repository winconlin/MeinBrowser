#!/usr/bin/env python3
"""Eigene synthetische exakte Integer-Literale für das WebIDL-Orakel."""
from pathlib import Path


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    cases = {
        "u64-max": str(2**64 - 1),
        "u64-overflow": str(2**64),
        "i64-min": str(-(2**63)),
        "i64-underflow": str(-(2**63) - 1),
        "beyond-number": str(2**53 + 1),
        "hex-max": "0xffffffffffffffff",
        "octal-max": "0" + format(2**64 - 1, "o"),
        "negative-zero": "-0X00",
        "invalid-octal": "09",
        "javascript-prefix": "0b1",
        "syntax-after-overflow": str(2**64) + "x",
        "leading-zeroes": "0" * 64,
    }
    for name, value in cases.items():
        (root / f"integer-literal-{name}").write_text(value, encoding="ascii")


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
