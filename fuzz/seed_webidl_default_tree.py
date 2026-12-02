#!/usr/bin/env python3
"""Eigene synthetische Dictionary-Defaults, ohne fremde Testdaten."""
from pathlib import Path


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    cases = {
        "empty": "dictionary D {}; dictionary V { D value={}; };",
        "event-init": "dictionary D { boolean composed=false; boolean bubbles=false; }; dictionary V { D value={}; };",
        "inherited": "dictionary B { long z=7; }; dictionary D : B { long a=8; }; dictionary V { D value={}; };",
        "partial": "dictionary D { long z=7; }; partial dictionary D { long a=8; }; dictionary V { D value={}; };",
        "nested": "dictionary B { long n=7; }; dictionary D { B child={}; }; dictionary V { D value={}; };",
        "repeated": "dictionary B { long n=7; }; dictionary D { B b={}; B a={}; }; dictionary V { D value={}; };",
        "absent": "dictionary D { double absent; boolean b=true; }; dictionary V { D value={}; };",
        "required": "dictionary D { required long need; }; dictionary V { D value={}; };",
        "sequence": "dictionary D { sequence<double> empty=[]; }; dictionary V { D value={}; };",
        "alias": "dictionary D {}; typedef D Alias; dictionary V { Alias value={}; };",
        "union": "dictionary D {}; dictionary V { (DOMString or D) value={}; };",
        "error-order": "dictionary D { required long z; double a=1.5; }; dictionary V { D value={}; };",
    }
    for name, value in cases.items():
        (root / f"default-tree-{name}").write_bytes(value.encode("utf-8"))


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
