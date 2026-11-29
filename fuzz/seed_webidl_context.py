#!/usr/bin/env python3
"""Generate original synthetic WebIDL context-attribute conformance seeds."""
from pathlib import Path
SEEDS = {
    "context-inheritance": "[SecureContext] interface Parent {}; interface Child : Parent {};",
    "context-inheritance-valid": "[CrossOriginIsolated] interface Parent {}; [CrossOriginIsolated] interface Child : Parent {};",
    "context-conflict": "[CrossOriginIsolated] interface I { [SecureContext] undefined run(); };",
    "context-redundant": "[SecureContext] interface I { [SecureContext] undefined run(); };",
    "context-partial": "[SecureContext] partial interface I { undefined run(); }; [SecureContext] interface I {};",
    "context-overload": "interface I { [SecureContext] undefined run(long value); undefined run(DOMString value); };",
    "context-static-groups": "interface I { [SecureContext] undefined run(long value); [CrossOriginIsolated] static undefined run(DOMString value); };",
    "context-unscopable": "interface I { [Unscopable] attribute long value; [Unscopable] getter long item(DOMString key); };",
    "context-unscopable-static": "interface I { [Unscopable] static undefined run(); };",
    "context-mixin-host": "interface mixin M { [SecureContext] undefined run(); }; [CrossOriginIsolated] interface I {}; I includes M;",
    "context-form": "interface I { [CrossOriginIsolated=Window] undefined run(); };",
    "context-opaque": "[Custom=(SecureContext,CrossOriginIsolated)] interface I { [Other=Unscopable] undefined run(); };",
}


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    for name, source in SEEDS.items():
        (root / name).write_bytes(source.encode("utf-8"))


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
