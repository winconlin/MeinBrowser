#!/usr/bin/env python3
"""Eigene synthetische Seeds für deklarierte Attribut-Metadaten erzeugen."""
from pathlib import Path

SEEDS = {
    "metadata-exposure": "[Global=Window,Exposed=*] interface Scope {}; [Exposed=Window] interface I {};",
    "metadata-secure": "[SecureContext] interface I { [Unscopable] undefined run(); };",
    "metadata-isolated": "[CrossOriginIsolated] interface I {};",
    "metadata-numeric": "interface I { undefined run([Clamp] long x,[EnforceRange] long y); };",
    "metadata-buffer": "typedef (DataView or Int8Array) Views; interface I { undefined run([AllowShared,AllowResizable] Views value); };",
    "metadata-string": "interface I { undefined run([LegacyNullToEmptyString] DOMString value); };",
    "metadata-default": "interface I { attribute long value; [Default] object toJSON(); };",
    "metadata-object": "interface I { [SameObject] readonly attribute I self; [NewObject] I copy(); };",
    "metadata-forward": "interface Target { attribute long value; }; interface I { [PutForwards=value] readonly attribute Target target; };",
    "metadata-setter": "interface I { [Replaceable] readonly attribute long x; [LegacyLenientSetter] readonly attribute long y; };",
    "metadata-this": "interface I { [LegacyLenientThis] attribute long value; };",
    "metadata-namespace": "namespace NS {}; [LegacyNamespace=NS] interface I {};",
    "metadata-no-object": "[LegacyNoInterfaceObject] interface I {};",
    "metadata-named-properties": "[LegacyOverrideBuiltIns,LegacyUnenumerableNamedProperties] interface I { getter DOMString namedItem(DOMString name); };",
    "metadata-callback": "[LegacyTreatNonObjectAsNull] callback F = undefined ();",
    "metadata-unforgeable": "interface I { [LegacyUnforgeable] readonly attribute long value; };",
    "metadata-factory-alias": "[LegacyFactoryFunction=Make(optional [Clamp] long value=0),LegacyWindowAlias=(Other,Third)] interface I {};",
    "metadata-unknown": "[Custom=(Clamp,Exposed=*,Nested=(NewObject))] interface I {};",
    "metadata-escaped": "[_SecureContext=\"🦀\"] interface I {};",
    "metadata-malformed": "[Exposed] interface I {};",
}


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    for name, source in SEEDS.items():
        (root / name).write_bytes(source.encode("utf-8"))


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
