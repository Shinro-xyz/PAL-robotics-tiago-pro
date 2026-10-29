#!/usr/bin/env python3
"""Execute tiago_pro_mujoco.launch.py and dump the launch arguments it forwards.

The launch file is loaded unmodified from the path given on the command line.
Nothing is installed and nothing is patched: this walks the LaunchDescription
the file itself builds and prints, for every include it creates, the
(name, value) pairs it forwards. A LaunchConfiguration value is printed by the
variable it reads, which is what makes a transposition visible.

Deliberately duck-typed rather than importing `launch`: this file is meant to be
readable and runnable both inside the image (where `launch` exists) and on a host
that has no ROS installation (where it does not). An include is recognised by
carrying `launch_arguments` and `launch_description_source`; a group by carrying
`actions`; a LaunchConfiguration by carrying `variable_name`.

Usage:  python3 probe-mujoco-args.py /path/to/tiago_pro_mujoco.launch.py
"""

import importlib.util
import sys
from importlib.machinery import SourceFileLoader
from types import ModuleType

INCLUDE_ATTRS = ("launch_arguments", "launch_description_source")


def load(path: str) -> ModuleType:
    # An explicit loader, because the evidence copy is named *.py.txt and
    # spec_from_file_location() would return a spec with no loader for that.
    loader = SourceFileLoader("tiago_pro_mujoco_launch", path)
    spec = importlib.util.spec_from_loader(loader.name, loader)
    if spec is None:
        raise SystemExit(f"cannot create a module spec for {path}")
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


def is_include(obj: object) -> bool:
    return all(hasattr(obj, a) for a in INCLUDE_ATTRS)


def substitution_text(value: object) -> str:
    """Flatten a substitution to text: a LaunchConfiguration names its variable.

    In this launch version `variable_name` is a list of TextSubstitution, not a
    str, so it has to be joined rather than compared.
    """
    name = getattr(value, "variable_name", None)
    if isinstance(name, str):
        return name
    parts: list[object] = list(name) if isinstance(name, (list, tuple)) else []
    if not parts:
        text = getattr(value, "text", None)
        return text if isinstance(text, str) else repr(value)
    out = []
    for part in parts:
        text = getattr(part, "text", None)
        out.append(text if isinstance(text, str) else repr(part))
    return "".join(out)


def describe(value: object) -> str:
    if hasattr(value, "variable_name"):
        return f"LaunchConfiguration('{substitution_text(value)}')"
    return substitution_text(value)


def as_list(value: object) -> list[object]:
    """Coerce the launch API's return value to a list without trusting its type."""
    if isinstance(value, (list, tuple)):
        return list(value)
    return []


def children_of(action: object) -> list[object]:
    """Sub-actions of a group or of a launch description, via the public API.

    GroupAction nests its children behind get_sub_entities(); LaunchDescription
    exposes `entities`. Includes are never descended into: walking into an
    IncludeLaunchDescription would load another package's launch file.
    """
    get_sub = getattr(action, "get_sub_entities", None)
    if callable(get_sub):
        return as_list(get_sub())
    return as_list(getattr(action, "entities", None))


def walk(action: object, depth: int = 0) -> list[tuple[object, int]]:
    """Every include reachable from this action, with its nesting depth.

    Returns a list rather than yielding, deliberately: the two AST lint rules
    active in this repo disagree about `yield` versus `yield from` here, and a
    plain accumulator sidesteps both.
    """
    if is_include(action):
        return [(action, depth)]
    found: list[tuple[object, int]] = []
    for child in children_of(action):
        found.extend(walk(child, depth + 1))
    return found


def pairs(inc: object) -> dict[str, object]:
    out: dict[str, object] = {}
    for item in getattr(inc, "launch_arguments", None) or []:
        if isinstance(item, tuple) and len(item) == 2:
            out[item[0]] = item[1]
    return out


def main() -> None:
    if len(sys.argv) != 2:
        raise SystemExit("usage: probe-mujoco-args.py <tiago_pro_mujoco.launch.py>")
    path = sys.argv[1]

    mod = load(path)
    ld = mod.generate_launch_description()

    includes: list[tuple[object, int]] = []
    for entity in getattr(ld, "entities", []):
        includes.extend(walk(entity))

    print(f"launch description built from {path}")
    print(f"includes found: {len(includes)}")
    print()

    for idx, (inc, depth) in enumerate(includes, 1):
        src = getattr(inc, "launch_description_source", None)
        where = getattr(src, "location", src)
        print(f"include #{idx}  depth={depth}  {where}")
        for name, value in pairs(inc).items():
            print(f"    {name:<28} <- {describe(value)}")
        print()

    print("wrist_model forwarding:")
    for inc, _ in includes:
        forwarded = pairs(inc)
        for side in ("left", "right"):
            key = f"wrist_model_{side}"
            if key in forwarded:
                print(f"    {key:<20} <- {describe(forwarded[key])}")


if __name__ == "__main__":
    main()
