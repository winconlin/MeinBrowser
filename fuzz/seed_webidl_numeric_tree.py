#!/usr/bin/env python3
"""Eigene synthetische Dictionary-Defaults mit Zahlenfeldern."""
from pathlib import Path


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    bodies = [
        "float x=1.5;", "bigint x=18446744073709551616;",
        "unrestricted float x=NaN;", "unrestricted double x=-Infinity;",
        "float x=-0.0;", "bigint x=-0;", "float? x=null;",
        "sequence<float> x=[]; float y=1.5;", "any absent; double x=1.25;",
        "required long z; float x=1.5;", "required long z; float x=1;",
    ]
    cases = [f"dictionary D {{ {body} }}; dictionary V {{ D value={{}}; }};" for body in bodies]
    cases.append("dictionary B { bigint z=18446744073709551616; }; dictionary D : B { float a=1.5; }; dictionary V { D value={}; };")
    for number, value in enumerate(cases):
        (root / f"numeric-tree-{number:02}").write_bytes(value.encode("ascii"))


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
