#!/usr/bin/env python3
"""Generate original synthetic Legacy declaration and inheritance seeds."""
from pathlib import Path

SEEDS = {
    "legacy-callback": "[LegacyTreatNonObjectAsNull] callback F=undefined (); interface I { attribute F? handler; };",
    "legacy-lenient": "interface I { [LegacyLenientThis] attribute long value; };",
    "legacy-no-object": "[LegacyNoInterfaceObject] interface A {}; [LegacyNoInterfaceObject] interface B : A {};",
    "legacy-constructor": "[LegacyNoInterfaceObject] interface I { constructor(); };",
    "legacy-override": "typedef DOMString Key; [LegacyOverrideBuiltIns] interface I { getter any (Key key); };",
    "legacy-override-partial": "interface I { getter any (DOMString key); }; [LegacyOverrideBuiltIns] partial interface I {};",
    "legacy-unenumerable": "[LegacyUnenumerableNamedProperties] interface A { getter any (DOMString key); }; interface B : A {};",
    "legacy-unenumerable-repeat": "[LegacyUnenumerableNamedProperties] interface A { getter any (DOMString key); }; [LegacyUnenumerableNamedProperties] interface B : A { getter any (DOMString key); };",
    "legacy-unforgeable": "interface A { [LegacyUnforgeable] attribute long value; }; interface B : A { undefined value(); };",
    "legacy-mixin-shadow": "interface mixin M { [LegacyUnforgeable] attribute long value; }; interface mixin N { undefined value(); }; interface A {}; interface B : A {}; A includes M; B includes N;",
    "legacy-mixin-self": "interface mixin M { [LegacyUnforgeable] attribute long value; }; interface A {}; interface B : A {}; A includes M; B includes M;",
    "legacy-mixin-siblings": "interface mixin M { [LegacyUnforgeable] attribute long value; }; interface mixin N { undefined value(); }; interface A {}; interface B {}; A includes M; B includes N;",
    "legacy-overload": "interface I { [LegacyUnforgeable] undefined run(); static undefined run(); };",
    "legacy-namespace": "[LegacyNamespace=NS] interface I {}; namespace NS {};",
    "legacy-namespace-target": "[LegacyNamespace=Missing] interface I {};",
    "legacy-namespace-conflict": "namespace NS {}; [LegacyNamespace=NS,LegacyNoInterfaceObject] interface I {};",
    "legacy-form": "[LegacyTreatNonObjectAsNull=Value] callback F=undefined ();",
    "legacy-opaque": "[Custom=(LegacyNoInterfaceObject)] interface I { [Other=LegacyUnforgeable] undefined run(); };",
}


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    for name, source in SEEDS.items():
        (root / name).write_bytes(source.encode("utf-8"))


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
