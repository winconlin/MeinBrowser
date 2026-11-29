#!/usr/bin/env python3
"""Generate original synthetic WebIDL Global declaration conformance seeds."""
from pathlib import Path

SEEDS = {
    "global-names": "[Global=(Window,Worker),Global=Shared] interface Scope {};",
    "global-shared": "[Global=(Dedicated,Worker)] interface A {}; [Global=(Shared,Worker)] interface B {};",
    "global-partial": "[Global=Window] partial interface Scope { getter any (Key key); }; interface Scope {}; typedef DOMString Key;",
    "global-partial-missing": "interface Scope { getter any (DOMString key); }; [Global=Window] partial interface Scope {};",
    "global-inheritance": "[Global=Window] interface Parent {}; interface Child : Parent {};",
    "global-legacy": "[LegacyOverrideBuiltIns] interface A {}; interface B : A {}; [Global=Worker] interface Scope : B {};",
    "global-member": "[Global=Worker] interface Scope { readonly attribute unsigned long length; getter long (unsigned long key); };",
    "global-overload": "[Global=Worker] interface Scope { undefined run(); undefined run(long value); };",
    "global-mixin-overload": "interface mixin M { undefined run(); undefined run(long value); }; [Global=Worker] interface Scope {}; Scope includes M;",
    "global-static-mixin": "interface mixin M { undefined run(); }; [Global=Worker] interface Scope { static undefined run(); }; Scope includes M;",
    "global-opaque": "[Custom=(Global,LegacyOverrideBuiltIns)] interface Parent {}; [Global=Worker] interface Scope : Parent {};",
    "global-form": "[Global=*] interface Scope {};",
}


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    for name, source in SEEDS.items():
        (root / name).write_bytes(source.encode("utf-8"))


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
