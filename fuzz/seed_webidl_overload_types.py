#!/usr/bin/env python3
"""Eigene synthetische Seeds für strukturelle Overload-Typregeln erzeugen."""
from pathlib import Path

SEEDS = {
    "overload-type-distinct": "interface I { undefined run(long x); undefined run(DOMString x); };",
    "overload-type-numeric": "interface I { undefined run(long x); undefined run(double x); };",
    "overload-type-common-index": "interface I { undefined run(long x,long y); undefined run(DOMString x,long y); undefined run(long x,DOMString y); };",
    "overload-type-prefix": "interface I { undefined run(long x,long y); undefined run(double x,DOMString y); };",
    "overload-type-optionality": "interface I { undefined run(long x,long y); undefined run(optional long x,DOMString y); };",
    "overload-type-alias": "typedef sequence<long> Values; interface I { undefined run(Values x,long y); undefined run(sequence<long> x,DOMString y); };",
    "overload-type-annotation": "interface I { undefined run([Clamp] long x,long y); undefined run(long x,DOMString y); };",
    "overload-type-union-prefix": "typedef (long or DOMString)? U; interface I { undefined run(U x,long y); undefined run((DOMString or long?) x,DOMString y); };",
    "overload-type-view-prefix": "typedef [AllowShared] (DataView or Int8Array) Views; interface I { undefined run(Views x,long y); undefined run(([AllowShared] Int8Array or [AllowShared] DataView) x,DOMString y); };",
    "overload-type-nullable": "dictionary D {}; interface I { undefined run(long? x,boolean tail); undefined run(D x,boolean tail); };",
    "overload-type-legacy-callback": "[LegacyTreatNonObjectAsNull] callback F = undefined (); dictionary D {}; interface I { undefined run(F x,boolean tail); undefined run(D x,boolean tail); };",
    "overload-type-hierarchy": "interface A {}; interface B : A {}; interface I { undefined run(A x); undefined run(B x); };",
    "overload-type-buffers": "interface I { undefined run(Int8Array x); undefined run(Uint8Array x); };",
    "overload-type-bigint": "interface I { undefined run(bigint x); undefined run(long x); };",
    "overload-type-bigint-union": "interface I { undefined run((bigint or DOMString) x); undefined run(long x); };",
    "overload-type-optional-width": "interface I { undefined run(long x,optional long y); undefined run(long x,optional DOMString y); };",
    "overload-type-variadic": "interface I { undefined run(long x,long... rest); undefined run(DOMString x,DOMString... rest); };",
    "overload-type-factory": "[LegacyFactoryFunction=Make(long x),LegacyFactoryFunction=Make(double x)] interface I {};",
    "overload-type-constructor": "interface I { constructor(long x); constructor(DOMString x); };",
    "overload-type-mixin": "interface mixin M { undefined run(long x); undefined run(DOMString x); }; interface I {}; I includes M;",
}


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    for name, source in SEEDS.items():
        (root / name).write_bytes(source.encode("utf-8"))


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
