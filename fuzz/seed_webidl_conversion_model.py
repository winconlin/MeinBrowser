#!/usr/bin/env python3
"""Eigene synthetische Typen für das JS-Konvertierungsmodell."""
from pathlib import Path


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    cases = [
        "dictionary V { [Clamp] octet value; };",
        "dictionary V { [EnforceRange] byte value; };",
        "dictionary V { octet value; };",
        "typedef float N; dictionary V { N value; };",
        "dictionary V { unrestricted double value; };",
        "dictionary V { USVString value; };",
        "dictionary V { ByteString value; };",
        'enum E { "x", "y" }; dictionary V { E value; };',
        "dictionary V { bigint value; };",
        "dictionary V { object value; };",
        "dictionary V { float? value; };",
        "dictionary V { [LegacyNullToEmptyString] DOMString value; };",
    ]
    for number, value in enumerate(cases):
        (root / f"conversion-model-{number:02}").write_bytes(value.encode("ascii"))


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
