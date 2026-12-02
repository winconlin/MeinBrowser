#!/usr/bin/env python3
"""Eigene synthetische Dezimal-/Spezialwerte, ohne fremde Testfälle."""
from pathlib import Path


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    cases = ["1.0", "-0.0", ".5", "1.", "08.5", "1e+2", "1e10000", "1e-10000", "NaN", "Infinity", "-Infinity", "1.0x"]
    for number, value in enumerate(cases):
        (root / f"float-literal-{number:02}").write_bytes(value.encode("ascii"))


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
