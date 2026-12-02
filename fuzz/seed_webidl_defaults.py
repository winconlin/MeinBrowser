#!/usr/bin/env python3
"""Eigene synthetische Typ-/Default-Deklarationen, keine fremden Testfälle."""
from pathlib import Path


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    cases = {
        "bool": "dictionary V { boolean value=true; };",
        "integer-max": "dictionary V { unsigned long long value=18446744073709551615; };",
        "integer-annotated": "typedef [Clamp] long N; dictionary V { N value=7; };",
        "string": 'dictionary V { DOMString value="\\n"; };',
        "enum": 'enum E {"a","é"}; dictionary V { E value="é"; };',
        "nullable": "dictionary V { long? value=null; };",
        "nullable-interface": "interface H {}; dictionary V { H? value=null; };",
        "union-integer": "dictionary V { (long or DOMString) value=7; };",
        "union-string": 'dictionary V { (DOMString or long) value="7"; };',
        "sequence": "dictionary V { sequence<DOMString> value=[ /* leer */ ]; };",
        "dictionary": "dictionary D {}; dictionary V { D value={}; };",
        "any-unsupported": "dictionary V { any value=undefined; };",
    }
    for name, value in cases.items():
        (root / f"default-value-{name}").write_bytes(value.encode("utf-8"))


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
