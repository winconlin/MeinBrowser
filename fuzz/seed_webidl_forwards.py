#!/usr/bin/env python3
"""Generate original synthetic WebIDL PutForwards conformance seeds."""
from pathlib import Path
SEEDS = {
    "forward-simple": "interface Value { attribute long text; }; interface I { [PutForwards=text] readonly attribute Value value; };",
    "forward-inherited": "interface Base { attribute long text; }; interface Value : Base {}; interface I { [PutForwards=text] readonly attribute Value value; };",
    "forward-mixin": "interface mixin M { attribute long text; }; interface Value {}; Value includes M; interface I { [PutForwards=text] readonly attribute Value value; };",
    "forward-self-cycle": "interface I { [PutForwards=value] readonly attribute I value; };",
    "forward-mutual-cycle": "interface A { [PutForwards=value] readonly attribute B value; }; interface B { [PutForwards=value] readonly attribute A value; };",
    "forward-missing": "interface Value {}; interface I { [PutForwards=text] readonly attribute Value value; };",
    "forward-form": "interface I { [PutForwards=\"text\"] readonly attribute object value; };",
    "forward-nullable": "interface Value { attribute long text; }; interface I { [PutForwards=text] readonly attribute Value? value; };",
    "forward-writable": "interface Value { attribute long text; }; interface I { [PutForwards=text] attribute Value value; };",
    "forward-static": "interface Value { attribute long text; }; interface I { [PutForwards=text] static readonly attribute Value value; };",
    "forward-duplicate": "interface Value { attribute long text; attribute long other; }; interface I { [PutForwards=text,PutForwards=other] readonly attribute Value value; };",
    "forward-shared-tail": "interface Leaf { attribute long text; }; interface Mid { [PutForwards=text] readonly attribute Leaf value; }; interface I { [PutForwards=value] readonly attribute Mid first; [PutForwards=value] readonly attribute Mid second; };",
}


def generate(root):
    root.mkdir(parents=True, exist_ok=True)
    for name, source in SEEDS.items():
        (root / name).write_bytes(source.encode("utf-8"))


if __name__ == "__main__":
    generate(Path(__file__).resolve().parent / "seeds" / "webidl")
