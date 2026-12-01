#!/usr/bin/env python3
"""Eigene synthetische Zahlen-/UTF-16-Seeds, keine fremden Testvektoren."""
from pathlib import Path
import struct


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    numbers = {
        "positive-zero": 0.0,
        "negative-zero": -0.0,
        "positive-infinity": float("inf"),
        "negative-infinity": float("-inf"),
        "negative-one": -1.0,
        "positive-half": 0.5,
        "negative-half": -0.5,
        "even-half": 2.5,
        "odd-half": 3.5,
        "safe-bound": float(2**53 - 1),
        "unsafe-bound": float(2**53),
        "negative-u64-remainder": -float(2**64 - 2048),
        "positive-u64-remainder": float(2**64 - 2048),
        "float-overflow-tie": float(2**128 - 2**103),
        "negative-underflow": -float(2**-151),
    }
    for name, number in numbers.items():
        (root / f"conversion-number-{name}").write_bytes(struct.pack("<d", number))
    (root / "conversion-number-nan-payload").write_bytes(struct.pack("<Q", 0xfff0000000000001))
    texts = {
        "bytes": "\0ÿ",
        "not-bytes": "Ā",
        "pair": "😀",
        "lone-surrogates": "\ud800A\udfff\udbff",
        "combining": "e\u0301\0",
    }
    for name, text in texts.items():
        (root / f"conversion-string-{name}").write_bytes(text.encode("utf-16-le", "surrogatepass"))


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
