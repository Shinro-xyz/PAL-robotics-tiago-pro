#!/usr/bin/env python3
"""Pre-flight admission: would this value run on this target, and why not?

This is the executable form of the `admission` field. It reads a target's
package set (only where we can ground it from an artefact), evaluates the
block's requirements against it, and prints a verdict with the first reason
that fails. A target we cannot read is reported as the block's claim, not as
a verdict.

Usage: python3 demo-a/tools/admit.py [--target <name>] [output.txt]
Exit code is 1 if a *grounded* verdict disagrees with the block's own claim.
"""

from __future__ import annotations

import os
import sys

try:
    import yaml
except ImportError:  # Debian ships PyYAML outside the venv's sys.path
    sys.path.append("/usr/lib/python3/dist-packages")
    import yaml

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
BLOCKS = os.path.join(ROOT, "demo-a", "blocks")
TARGETS = os.path.join(ROOT, "demo-a", "targets.yaml")
PRODUCT = os.path.join(ROOT, "demo-a", "products", "tiago_pro.yaml")


def load_yaml(path: str) -> dict:
    try:
        with open(path, encoding="utf8") as fh:
            return yaml.safe_load(fh) or {}
    except OSError as exc:
        print(f"cannot read {path}: {exc}", file=sys.stderr)
        sys.exit(2)


def deb_name(package: str) -> str:
    """Block packages are ros2 names; the image list is deb names."""
    return package.replace("_", "-")


def packages_of(target: dict) -> set[str] | None:
    source = target.get("packages_from")
    if not source:
        return None
    try:
        with open(os.path.join(ROOT, source), encoding="utf8") as fh:
            return {line.strip() for line in fh if line.strip()}
    except OSError:
        return None


def distro_ok(requires: str, target_distro: str) -> bool:
    if not requires or str(requires).strip().lower() == "any":
        return True
    if ">= alum" in str(requires):
        return target_distro in {"alum", "boron", "cobalt"}
    return True


def menu_of(product: dict) -> tuple[set[str] | None, str]:
    """The host's own menu, read from its YAML -- not copied by hand."""
    menu = product.get("menu") or {}
    source = menu.get("source")
    repos_root = product.get("repos_root", "")
    if not source:
        return None, "no menu source"
    try:
        with open(os.path.join(ROOT, repos_root, source), encoding="utf8") as fh:
            data = yaml.safe_load(fh) or {}
    except OSError:
        return None, f"cannot read {source}"
    choices = (data.get(menu.get("key", "")) or {}).get("choices")
    if not choices:
        return None, f"no choices for {menu.get('key')}"
    declared = set(menu.get("values") or [])
    if set(choices) != declared:
        return set(choices), f"manifest drifts from source (source has {sorted(choices)})"
    return set(choices), "matches source"


def evaluate(
    block: dict, target: dict, available: set[str] | None, menu: set[str] | None
) -> tuple[str, list[str]]:
    """(verdict, reasons_that_fail). verdict is adopt/refuse/unknown."""
    admission = block.get("admission") or {}
    reasons: list[str] = []
    value = block.get("launch_value") or block.get("id")

    # A value the host does not dispatch is refused before any process starts,
    # which is a different (and much cheaper) failure than a missing package.
    if menu is not None and value not in menu:
        reasons.append(
            "menu: the host's launch argument does not accept this value "
            "(refused at declaration, 0 processes)"
        )

    if not distro_ok(admission.get("requires_distro", "any"), target.get("distro", "")):
        reasons.append(
            f"distro: needs {admission.get('requires_distro')}, target is {target.get('distro')}"
        )

    if target.get("simulation") == "gazebo":
        sim = (block.get("simulation") or {}).get("gazebo")
        if sim in (None, "absent"):
            reasons.append("simulation: no gazebo branch declared")

    if available is not None:
        missing = [
            pkg
            for pkg in admission.get("requires") or []
            if deb_name(pkg) not in available
        ]
        if missing:
            reasons.append("packages: absent on target -> " + ", ".join(missing))

    return ("refuse" if reasons else "accept"), reasons


def main() -> None:
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    only = sys.argv[sys.argv.index("--target") + 1] if "--target" in sys.argv else None
    out_path = args[0] if args else None

    targets = load_yaml(TARGETS).get("targets") or {}
    product = load_yaml(PRODUCT)
    menu, menu_note = menu_of(product)
    lines: list[str] = []
    disagreements = grounded = 0

    lines.append("Pre-flight admission - the executable form of the `admission` field")
    lines.append("")

    try:
        names = sorted(os.listdir(BLOCKS))
    except OSError as exc:
        print(f"cannot list {BLOCKS}: {exc}", file=sys.stderr)
        sys.exit(2)

    for name in names:
        if not name.endswith(".yaml"):
            continue
        block = load_yaml(os.path.join(BLOCKS, name))
        value = block.get("id", name[:-5])
        claim_map = (block.get("admission") or {}).get("targets") or {}

        lines.append(f"===== {value}")
        for target_name, target in targets.items():
            if only and target_name != only:
                continue
            available = packages_of(target)
            claim = claim_map.get(target_name, "(unstated)")
            if available is None:
                lines.append(
                    f"  {target_name:18} UNVERIFIED   block claims {claim}; "
                    f"target package set unresolved"
                )
                continue
            grounded += 1
            verdict, reasons = evaluate(block, target, available, menu)
            agree = verdict == claim
            if not agree:
                disagreements += 1
            lines.append(
                f"  {target_name:18} {verdict.upper():11}  block claims {claim}"
                f"   {'agree' if agree else 'DISAGREE'}"
            )
            for reason in reasons:
                lines.append(f"      - {reason}")
        lines.append("")

    lines.append(f"menu: {menu_note}")
    lines.append(f"--- {grounded} grounded evaluations, {disagreements} disagreement(s)")
    text = "\n".join(lines) + "\n"

    if out_path:
        try:
            with open(out_path, "w", encoding="utf8") as fh:
                fh.write(text)
        except OSError as exc:
            print(f"cannot write {out_path}: {exc}", file=sys.stderr)
            sys.exit(2)
        print(f"wrote {out_path} ({grounded} grounded, {disagreements} disagree)")
    else:
        print(text)
    sys.exit(1 if disagreements else 0)


if __name__ == "__main__":
    main()
