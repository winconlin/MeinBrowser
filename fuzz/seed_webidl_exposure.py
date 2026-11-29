#!/usr/bin/env python3
"""Generate original synthetic Exposed declaration and host-intersection seeds."""
from pathlib import Path

GLOBALS = "[Global=Window,Exposed=*] interface Win {}; [Global=Worker,Exposed=*] interface Work {};"
SEEDS = {
    "exposure-finite": "[Exposed=(Worker,Window)] interface I {};",
    "exposure-wildcard": "[Exposed=*] namespace N { undefined run(); };",
    "exposure-unknown": "[Exposed=Missing] interface I {};",
    "exposure-duplicate": "[Exposed=(Window,Window)] interface I {};",
    "exposure-missing": "interface I {};",
    "exposure-callback": "callback interface C { const long value=1; };",
    "exposure-partial": "[Exposed=Window] partial interface I { undefined run(); }; [Exposed=(Window,Worker)] interface I {};",
    "exposure-partial-subset": "[Exposed=Window] interface I {}; [Exposed=Worker] partial interface I {};",
    "exposure-inheritance": "[Exposed=Window] interface A {}; [Exposed=Worker] interface B : A {};",
    "exposure-redundant": "[Exposed=*] interface I {}; [Exposed=Window] partial interface I { [Exposed=Window] undefined run(); };",
    "exposure-mixin-empty": "[Exposed=Worker] interface mixin M { undefined run(); }; [Exposed=Window] interface I {}; I includes M;",
    "exposure-mixin-host": "interface mixin M { undefined run(); }; [Exposed=Window] interface I {}; I includes M;",
    "exposure-overload": "[Exposed=*] interface I { [Exposed=Window] undefined run(); undefined run(long value); };",
    "exposure-partial-overload": "[Exposed=*] namespace N { [Exposed=Window] undefined run(long value); }; [Exposed=Window] partial namespace N { undefined run(DOMString value); };",
    "exposure-form": "[Exposed=()] interface I {};",
    "exposure-opaque": "[Exposed=*,Custom=(Exposed)] interface I { [Other=Exposed] undefined run(); };",
}


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    for name, source in SEEDS.items():
        (root / name).write_bytes((GLOBALS + source).encode("utf-8"))


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
