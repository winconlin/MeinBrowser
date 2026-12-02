#!/usr/bin/env python3
"""Eigene mathematische Integer-Tokens, ohne fremde Testdaten."""
from pathlib import Path


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    cases = ["0", "-0", "0x0", "18446744073709551616", "-18446744073709551616", str(2**128-1), "0x1"+"0"*1200, "01"+"0"*1600, "1"+"0"*1000, "0x"+"f"*4094, "08", "9"*100+"x"]
    for number, value in enumerate(cases):
        (root / f"bigint-literal-{number:02}").write_bytes(value.encode("ascii"))


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
