#!/usr/bin/env python3
"""Generate original synthetic overload declarations; no external web content."""
from pathlib import Path

SEEDS = {
    "overload-ordinary": "interface I { undefined run(long x); undefined run(DOMString x); };",
    "overload-optional": "interface I { undefined run(long x,optional DOMString y); };",
    "overload-variadic": "interface I { undefined run(long x,DOMString... rest); };",
    "overload-optional-variadic": "interface I { undefined run(optional long x,DOMString... rest); };",
    "overload-required-tail": "interface I { undefined run(optional long x,DOMString y); };",
    "overload-maximum": "interface I { undefined run(long... values); undefined run(DOMString a,DOMString b,DOMString c); };",
    "overload-zero": "interface I { undefined run(); undefined run(optional long x); };",
    "overload-variadic-zero": "interface I { undefined run(long... x); undefined run(DOMString... x); };",
    "overload-constructor": "interface I { constructor(long x); constructor(DOMString x); };",
    "overload-constructor-zero": "interface I { constructor(); constructor(optional long x); };",
    "overload-factory": "[LegacyFactoryFunction=Make(long x),LegacyFactoryFunction=Make(DOMString x)] interface I {};",
    "overload-factory-zero": "[LegacyFactoryFunction=Make(),LegacyFactoryFunction=Make(optional long x)] interface I {};",
    "overload-callback": "callback F = undefined (optional long x,DOMString... rest);",
    "overload-static": "interface I { undefined run(long x); static Promise<long> run(DOMString x); };",
    "overload-promise": "interface I { Promise<long> run(long x); undefined run(DOMString x); };",
    "overload-promise-alias": "typedef [Opaque] Promise<long> P; interface I { P run(long x); Promise<DOMString> run(DOMString x); };",
    "overload-mixin": "interface mixin M { undefined run(long x); undefined run(DOMString x); }; interface I {}; I includes M;",
    "overload-inheritance": "interface A { undefined run(long x); }; interface B : A { undefined run(DOMString x); };",
    "overload-namespace": "namespace N { undefined run(long x); undefined run(DOMString x); };",
    "overload-same-category": "interface I { undefined run(long x); undefined run(double x); };",
}


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    for name, source in SEEDS.items():
        (root / name).write_bytes(source.encode("utf-8"))


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
