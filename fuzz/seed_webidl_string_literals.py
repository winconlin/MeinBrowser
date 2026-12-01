#!/usr/bin/env python3
"""Eigene synthetische WebIDL-String-Defaults, einschließlich Steuerzeichen."""
from pathlib import Path


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    cases = {
        "empty": '""',
        "ascii": '"text"',
        "latin1": '"éÿ"',
        "not-bytes": '"Ā"',
        "supplementary": '"😀"',
        "combining": '"e\u0301"',
        "literal-escape": '"\\u0041\\n"',
        "trailing-backslash": '"a\\"',
        "interior-quote": '"a\\"b"',
        "controls": '"a\n\0\tb"',
        "outside-whitespace": ' "text" ',
        "unquoted": "null",
    }
    for name, value in cases.items():
        (root / f"string-literal-{name}").write_bytes(value.encode("utf-8"))


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
