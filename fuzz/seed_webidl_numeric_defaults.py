#!/usr/bin/env python3
"""Eigene synthetische typisierte Zahlen-Defaults."""
from pathlib import Path


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    cases = [
        "dictionary V { float value=1.5; };",
        "dictionary V { double value=1.25; };",
        "typedef float N; dictionary V { N value=1.5; };",
        "dictionary V { unrestricted float value=NaN; };",
        "dictionary V { unrestricted double value=-Infinity; };",
        "dictionary V { float value=-0.0; };",
        "dictionary V { bigint value=18446744073709551616; };",
        "typedef bigint B; dictionary V { B value=-0x10000000000000001; };",
        "dictionary V { (float or DOMString) value=1.5; };",
        'dictionary V { (DOMString or float) value="x"; };',
        "dictionary V { bigint? value=null; };",
        "interface I { const unrestricted double value=NaN; };",
    ]
    for number, value in enumerate(cases):
        (root / f"numeric-default-{number:02}").write_bytes(value.encode("ascii"))


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
