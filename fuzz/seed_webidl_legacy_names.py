#!/usr/bin/env python3
"""Generate original synthetic typed factory and Window-alias conformance seeds."""
from pathlib import Path

SEEDS = {
    "factory-typed": "[LegacyFactoryFunction=Make(Value value)] interface I {}; typedef long Value;",
    "factory-default": "[LegacyFactoryFunction=Make(optional octet value=256)] interface I {};",
    "factory-duplicate-arg": "[LegacyFactoryFunction=Make(long value,long _value)] interface I {};",
    "factory-variadic": "[LegacyFactoryFunction=Make(long... values,long tail)] interface I {};",
    "factory-clamp": "[LegacyFactoryFunction=Make([Clamp] long value)] interface I {};",
    "factory-clamp-invalid": "[LegacyFactoryFunction=Make([Clamp] DOMString value)] interface I {};",
    "factory-same-owner": "[LegacyFactoryFunction=Make(long value),LegacyFactoryFunction=Make(DOMString value)] interface I {};",
    "factory-other-owner": "[LegacyFactoryFunction=Make()] interface A {}; [LegacyFactoryFunction=Make()] interface B {};",
    "factory-no-object": "[LegacyNoInterfaceObject,LegacyFactoryFunction=I()] interface I {};",
    "factory-global": "[Global=Window,LegacyFactoryFunction=Make()] interface Scope {};",
    "factory-unknown-type": "[LegacyFactoryFunction=Make(Missing value)] interface I {};",
    "factory-placement": "interface I { [LegacyFactoryFunction=Make(Missing value)] undefined run(); };",
    "factory-form": "[LegacyFactoryFunction=Make] interface I {};",
    "factory-opaque": "[Custom=(LegacyFactoryFunction=Make(Missing value))] interface I {};",
    "alias-list": "[LegacyWindowAlias=(Second,First)] interface I {};",
    "alias-duplicate": "[LegacyWindowAlias=(Other,Other)] interface I {};",
    "alias-repeat": "[LegacyWindowAlias=Other,LegacyWindowAlias=Other] interface I {};",
    "alias-factory-collision": "[LegacyFactoryFunction=Other(),LegacyWindowAlias=Other] interface I {};",
    "alias-interface-collision": "interface Other {}; [LegacyWindowAlias=Other] interface I {};",
    "alias-exposure": "[Global=(Window,Worker),Exposed=*] interface Scope {}; [Exposed=Worker,LegacyWindowAlias=Other] interface I {};",
}


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    for name, source in SEEDS.items():
        (root / name).write_bytes(source.encode("utf-8"))


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
