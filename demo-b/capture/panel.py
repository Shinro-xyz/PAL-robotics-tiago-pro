#!/usr/bin/env python3
"""The Cake panel: one screen of what the resident is doing, read from a run directory.

Four regions, in the order the demo presents them (`ledger.md` D.2, layout approved by the
owner):

    RESIDENT      the process that holds the Plan: pid, epoch, signature policy, plan digest
    PROCESS TREE  every slot: capsule prefix, generation before/after, the pid it forked to
    EBR           the end-effector replacement: value, controllers, description, both clocks
    VERDICTS      the last rows of `record.jsonl`, newest first

**Every cell comes from a file in the run directory** — `record.jsonl`, `resident.out`,
`resident.conf`, `probe-list-slots.out`, `processes-*.txt`, `slot-evidence.tar` — and nothing
is polled from the container. That is the point of the thing: the panel needs no privileges,
it cannot perturb a timing, and a replay of a committed run (`pal-findings/runs/cake-swap-24/`)
renders the same screen it rendered live, so a frame in the video can always be matched to a
committed row.

    ./panel.py --run ../../pal-findings/runs/cake-swap-24          # one frame, then exit
    ./panel.py --run ../../pal-findings/runs/cake-swap-31 --watch   # live, redraw on change

A run that is only half written (a live run) renders what exists: a region whose file is
missing says so instead of guessing. Nothing here is invented, including the clocks — the
`criterion-4-clock` measure is the swap's own number, and the header clock is the span of the
rows actually on disk.
"""

from __future__ import annotations

import argparse
import json
import re
import signal
import sys
import tarfile
import time
from pathlib import Path

# The Plan's slot order, from `demo-b/cake/src/pal.rs::pal_set`. The panel draws the tree in
# this order rather than alphabetically because it is the order the transaction forks in, and
# a viewer comparing the screen to the record should see the same list.
SLOT_ORDER = ["gz", "rsp", "mg", "pm2", "gs1", "gs2", "model-swap", "spawners"]

# slot -> the substring that identifies its child in a `processes-*.txt` snapshot, and the
# human name for the row. Mirrors `pal_set`; `test_panel.py` asserts every pattern is a
# literal that appears in that file, so a slot table edit that forgets the panel fails a test
# instead of silently mislabelling the demo.
SLOT_CHILD = {
    "gz": ("pal_gazebo.launch.py", "launch pal_gazebo"),
    "rsp": ("robot_state_publisher.launch.py", "launch rsp"),
    "mg": ("move_group.launch.py", "launch move_group"),
    "pm2": ("play_motion2", "launch play_motion2"),
    "gs1": ("pal_pro_gripper_wrapper.launch.py", "launch grasper"),
    "gs2": ("pal_pro_gripper_wrapper.launch.py", "launch grasper"),
    "model-swap": ("model_swap.py", "model_swap.py"),
    "spawners": ("spawner_step.py", "spawner_step.py"),
}
# The grasper pair shares one launch file and differs by `side:=`. On the no-end-effector Plan
# both are `/bin/sleep infinity` instead (`pal.rs`: a slot cannot be removed, so it goes inert).
GRASPER_SIDE = {"gs1": "side:=right", "gs2": "side:=left"}

# Criterion 1's witness: the process the closure leaves alone, and the one whose pid the
# record asserts. Named here so the row can show it beside its slot's own child.
WITNESS = "gzserver"


# ---------------------------------------------------------------- reading the run


def _lines(path: Path) -> list[str]:
    try:
        return path.read_text(errors="replace").splitlines()
    except OSError:
        return []


def read_rows(run: Path) -> list[dict]:
    """The record, tolerating the half-written last line of a live run."""
    rows: list[dict] = []
    for line in _lines(run / "record.jsonl"):
        line = line.strip()
        if not line:
            continue
        try:
            rows.append(json.loads(line))
        except json.JSONDecodeError:
            continue  # a line being appended right now
    return rows


def read_kv(path: Path) -> dict[str, str]:
    """`key value` lines, first word is the key (resident.conf writes `key = value`)."""
    out: dict[str, str] = {}
    for line in _lines(path):
        if not line.strip():
            continue
        key, _, rest = line.partition(" ")
        out.setdefault(key, rest.strip().lstrip("=").strip())
    return out


def read_slots(run: Path) -> dict[str, dict]:
    """Per-slot rows from the last `ListSlots` answer, keyed by slot name."""
    slots: dict[str, dict] = {}
    for line in _lines(run / "probe-list-slots.out"):
        if not line.startswith("slot "):
            continue
        fields: dict[str, str] = {}
        for token in line.split()[1:]:
            key, _, value = token.partition("=")
            fields[key] = value
        name = fields.get("name")
        if name:
            slots[name] = fields
    return slots


def read_resident(run: Path) -> dict[str, str]:
    """What the resident said about itself: its pid, its plan, and how it stopped."""
    info: dict[str, str] = {}
    for line in _lines(run / "resident.out"):
        for pattern, key in (
            (r"ready pid=(\d+)", "pid"),
            (r"plan active bindings=(\d+)", "bindings"),
            (r"plan active .*digest=([0-9a-f]{64})", "digest"),
            (r"plan active .*epoch=(\d+)", "epoch"),
            (r"plan active .*resources=(\d+)", "resources"),
            (r"plan active .*slots=(\d+)", "slots"),
        ):
            found = re.search(pattern, line)
            if found:
                info.setdefault(key, found.group(1))
        found = re.search(r"shutdown drain (.*)$", line)
        if found:
            info["drain"] = found.group(1)
    return info


def read_snapshot(run: Path, prefer: str | None, live: bool) -> tuple[str, dict[str, str]]:
    """`pid → cmdline` per process, from the snapshot that answers for the moment on screen.

    A finished run has several snapshots and the interesting one is the latest *before* the
    shutdown (`processes-B.txt` after the swap; `-C` when the run reverted; `-A` at boot,
    when the swap never came up). A live run only ever has what was just written.
    """
    candidates = sorted(run.glob("processes-*.txt"), key=lambda p: p.stat().st_mtime)
    if not candidates:
        return "", {}
    chosen: Path | None = None
    if prefer:
        named = run / prefer
        chosen = named if named.exists() else None
    elif live:
        chosen = candidates[-1]
    else:
        for suffix in ("processes-B.txt", "processes-C.txt", "processes-A.txt"):
            if (run / suffix).exists():
                chosen = run / suffix
                break
        chosen = chosen or candidates[-1]
    if chosen is None:
        return "", {}
    processes: dict[str, str] = {}
    for line in _lines(chosen):
        pid, _, cmdline = line.partition(":")
        pid = pid.strip()
        if pid.isdigit() and cmdline.strip():
            processes[pid] = cmdline.strip()
    return chosen.name, processes


def _first_line(text: str) -> str | None:
    """The helper's verdict is its first line; an empty file is 'no verdict', not an IndexError.

    `export_evidence` tars whatever is on disk, and a helper killed between truncating its
    verdict file and writing it leaves a zero-byte one — while `--watch` is running, that would
    take the panel down mid-recording.
    """
    lines = text.strip().splitlines()
    return lines[0] if lines else None


def read_verdicts(run: Path, verdict_dir: Path | None) -> dict[str, str]:
    """The helpers' own verdict lines — the child's statement, not the driver's summary."""
    out: dict[str, str] = {}
    if verdict_dir is not None:
        for name in ("model-swap", "spawners"):
            path = verdict_dir / name
            if path.exists():
                line = _first_line(path.read_text(errors="replace"))
                if line is not None:
                    out[name] = line
        return out
    archive = run / "slot-evidence.tar"
    if not archive.exists():
        return out
    try:
        with tarfile.open(archive) as tar:
            for name in ("model-swap", "spawners"):
                try:
                    member = tar.extractfile(f"child/verdicts/{name}")
                    if member is not None:
                        line = _first_line(member.read().decode(errors="replace"))
                        if line is not None:
                            out[name] = line
                except KeyError:
                    pass
    except (tarfile.TarError, OSError):
        pass
    return out


# ---------------------------------------------------------------- reading the rows


def detail_of(rows: list[dict], check: str) -> str | None:
    for row in reversed(rows):
        if row.get("check") == check or row.get("measure") == check:
            return row.get("detail", "")
    return None


def ok_of(rows: list[dict], check: str) -> bool | None:
    for row in reversed(rows):
        if row.get("check") == check:
            return bool(row.get("ok"))
    return None


GENS = re.compile(r"([\w-]+):(\d+)")


def parse_gens(text: str | None, which: str | None = None) -> dict[str, int]:
    """`gs1:1 gs2:1` → {'gs1': 1, 'gs2': 1}.

    A `verdict` row carries **two** lists in one detail string (`gens before=[…] after=[…]`), so
    scanning the whole text silently returns whatever came last — correct only because callers
    happen to want the last one. `which` ("before" / "after") picks a list by name and is what
    the caller should pass; without it the whole text is scanned, last occurrence winning, which
    is right for a row that only has one list (`snapshot-before`).
    """
    if which is not None:
        found = re.search(rf"{which}=\[([^\]]*)\]", text or "")
        text = found.group(1) if found else ""
    return {name: int(gen) for name, gen in GENS.findall(text or "")}


def parse_list(text: str | None, key: str) -> set[str]:
    """`unchanged=[gz ] changed=[gs1 …]` → the names under `key`."""
    found = re.search(rf"{key}=\[([^\]]*)\]", text or "")
    return set(found.group(1).split()) if found else set()


def parse_pairs(text: str | None) -> dict[str, tuple[str, str | None]]:
    """`active=[a b] expected=[a b c]` → the two name lists, so the panel can show 7 → 5."""
    out: dict[str, tuple[str, str | None]] = {}
    active = re.search(r"active=\[([^\]]*)\]", text or "")
    expected = re.search(r"expected=\[([^\]]*)\]", text or "")
    if active:
        out["active"] = (active.group(1), None)
    if expected:
        out["expected"] = (expected.group(1), None)
    return out


def parse_witness(text: str | None) -> tuple[str, str] | None:
    """`gzserver pid 170 -> 170: …` → ('170', '170')."""
    found = re.search(rf"{WITNESS} pid (\d+) -> (\d+)", text or "")
    return (found.group(1), found.group(2)) if found else None


def parse_clock(text: str | None) -> tuple[str | None, str | None]:
    """The criterion-4 measure: the swap's own seconds, and the baseline's."""
    swap = re.search(r"=\s*([0-9.]+)\s*s;\s*the baseline", text or "")
    base = re.search(r"the baseline's relaunch on the same line =\s*([0-9.]+)\s*s", text or "")
    return (swap.group(1) if swap else None, base.group(1) if base else None)


def parse_apply_ms(text: str | None) -> str | None:
    found = re.search(r"COMPLETED in (\d+)ms", text or "")
    return found.group(1) if found else None


def parse_from_to(rows: list[dict], run: Path, resident: dict[str, str]) -> tuple[str, str]:
    """Which two sets the swap is between.

    The verdict row names them when it ran; a fault run has no such row, so fall back to the
    manifests: the resident's own start digest names the *from* Plan, and the other manifest
    is the *to* one. Derived from files, never assumed.
    """
    verdict = detail_of(rows, "verdict") or ""
    found = re.search(r"(?:kept|restored):\s*(pal-[\w-]+|\S+)\s*->\s*(\S+?)(?:;|$)", verdict)
    if found:
        return found.group(1), found.group(2)
    restored = re.search(r"(\S+) is active again", verdict)
    if restored:
        return restored.group(1), "?"
    start = resident.get("digest")
    sets: dict[str, str] = {}
    for manifest in sorted(run.glob("manifest-*.txt")):
        plan = read_kv(manifest)
        if plan.get("plan_digest"):
            sets[manifest.stem.removeprefix("manifest-")] = plan["plan_digest"]
    if start and len(sets) == 2:
        from_set = next((name for name, digest in sets.items() if digest == start), None)
        to_set = next((name for name in sets if name != from_set), None)
        if from_set and to_set:
            return from_set, to_set
    names = sorted(sets)
    return (names[0], names[1]) if len(names) == 2 else ("?", "?")


# ---------------------------------------------------------------- drawing


def mmss(seconds: float) -> str:
    if seconds <= 0:
        return "00:00.0"
    minutes, rest = divmod(seconds, 60)
    return f"{int(minutes):02d}:{rest:04.1f}"


class Frame:
    """A fixed-width box. Every line is padded to the same inner width, so the borders line
    up on screen — a panel whose `│` column wanders reads as broken on video."""

    def __init__(self, width: int) -> None:
        self.width = max(width, 40)
        self.lines: list[str] = ["┌" + "─" * self.width + "┐"]

    def row(self, text: str = "") -> None:
        self.lines.append("│" + _pad(text, self.width) + "│")

    def rule(self, title: str = "") -> None:
        if not title:
            self.lines.append("├" + "─" * self.width + "┤")
            return
        label = f" {title} "[: self.width]
        self.lines.append("├" + label + "─" * max(self.width - len(label), 0) + "┤")

    def close(self) -> str:
        self.lines.append("└" + "─" * self.width + "┘")
        return "\n".join(self.lines)


def _pad(text: str, width: int) -> str:
    if len(text) > width:
        text = text[: width - 1] + "…"
    return text[:width].ljust(width)


def _tick(value: bool | None) -> str:
    return "" if value is None else (" ✓" if value else " ✘")


def render(run: Path, width: int, verdict_dir: Path | None, prefer: str | None, live: bool) -> str:
    rows = read_rows(run)
    resident = read_resident(run)
    conf = read_kv(run / "resident.conf")
    slots = read_slots(run)
    snapshot_name, processes = read_snapshot(run, prefer, live)
    verdicts = read_verdicts(run, verdict_dir)
    from_set, to_set = parse_from_to(rows, run, resident)

    # Clocks: the rows carry their own stamps (run-swap.sh writes `at` on every row), so the
    # header clock is the span of what is on disk — replay and live render the same number.
    stamps = [r["at"] for r in rows if isinstance(r.get("at"), (int, float))]
    t0 = stamps[0] if stamps else None
    span = (stamps[-1] - t0) if len(stamps) > 1 else 0.0
    if live and t0 is not None:
        span = max(span, time.time() - t0)

    frame = Frame(width)
    head = f" CAKE KERNEL ─ {run.name or 'run'} ── {from_set} → {to_set}"
    frame.row(head + (f" ── clock {mmss(span)}s" if t0 is not None else " ── replay"))

    # ── RESIDENT ───────────────────────────────────────────────────────────────────────
    frame.rule("RESIDENT")
    policy = conf.get("signature_policy", "?")
    digest = resident.get("digest", "")
    frame.row(
        f" plan-resident-fork pid {resident.get('pid', '—')}"
        f" · epoch {resident.get('epoch', '—')}"
        f" · signature_policy={policy}"
    )
    frame.row(
        f" active plan {from_set} {digest[:8]}{'…' if digest else ''}"
        f" · slots {resident.get('slots', '—')} · resources {resident.get('resources', '—')}"
        f" · bindings {resident.get('bindings', '—')}"
    )
    ring = read_kv(run / "probe-list-slots.out").get("flight_sequence_next")
    state = read_kv(run / "probe-list-slots.out").get("transaction_state")
    frame.row(
        f" flight ring {'sequence ' + ring if ring else '—'}"
        f" · transaction_state {state or '—'}"
        f" · snapshot {snapshot_name or '—'}"
    )

    # ── PROCESS TREE ───────────────────────────────────────────────────────────────────
    frame.rule("PROCESS TREE (fork + exec, one supervisor payload per slot)")
    before = parse_gens(detail_of(rows, "snapshot-before"))
    after = parse_gens(detail_of(rows, "verdict"), "after")
    predicted_unchanged = parse_list(detail_of(rows, "predicted"), "unchanged")
    children = assign_children(processes)
    # Only the `gz-witness` row carries a pid **pair**. `snapshot-before` names one gzserver pid
    # (`gzserver=172`), which is not a transition, so the old `or parse_witness(snapshot-before)`
    # fallback could never match — a run without a witness row simply has no pair to show.
    witness = parse_witness(detail_of(rows, "gz-witness"))
    # `exit` is a claim about a process, so it needs a file that looked: with no snapshot at all
    # (a live run before `processes-A.txt` is written) the honest cell is "not known yet", which
    # is `—`. Printing `exit` there said every slot had been reaped while the world was visibly
    # running — visible in the committed video's first seconds.
    have_snapshot = bool(processes)
    for slot in SLOT_ORDER:
        info = slots.get(slot, {})
        capsule = info.get("capsule", "")[:6]
        gen_before = before.get(slot)
        # Two different questions, kept apart: what the *record* measured after the swap (the
        # `verdict` row's `after=[…]`), and what `ListSlots` says right now. A run whose record
        # predates that row has no measured transition — and printing the file's number as if it
        # were the second half of an arrow would claim a swap on no evidence (measured on the
        # fault run, which reads `1→1` while three generations came and went).
        gen_after = after.get(slot)
        gen_now = _int(info.get("generation"))
        gens = (
            f"{gen_before}→{gen_after}"
            if gen_before is not None and gen_after is not None
            else (str(gen_now) if gen_now is not None else "—")
        )
        pid = children.get(slot, "—")
        label = SLOT_CHILD[slot][1]
        if slot == "gz" and witness:
            action = f"witness {witness[0]}→{witness[1]}"
        elif slot in predicted_unchanged:
            action = "unchanged ✓"
        elif gen_before is not None and gen_after is not None and gen_after > gen_before:
            action = "Recreated"
        elif gen_before is None or gen_after is None:
            action = "not in the record"
        else:
            action = "—"
        frame.row(
            f" {slot:<10} {capsule + '…' if capsule else '—':<7} gen {gens:<5} "
            f"{('fork ' + pid) if pid != '—' else ('exit' if have_snapshot else '—'):<10}"
            f" {label:<18} {action}"
        )
    drain = resident.get("drain")
    if drain:
        frame.row(" " + _drain_line(drain))

    # ── EBR ────────────────────────────────────────────────────────────────────────────
    frame.rule("EBR (end-effector replacement)")
    controllers = parse_pairs(detail_of(rows, "controllers"))
    active_n = len(controllers["active"][0].split()) if "active" in controllers else None
    expected_n = len(controllers["expected"][0].split()) if "expected" in controllers else None
    counts = (
        f"controllers {active_n}/{expected_n}"
        if active_n is not None
        else "controllers —"
    )
    description = detail_of(rows, "description")
    boot_description = detail_of(rows, "boot-description")
    plan_check = ok_of(rows, "plan-check")
    frame.row(
        f" value {from_set} → {to_set} · {counts}"
        f" · plan-check{_tick(plan_check) if plan_check is not None else ' —'}"
    )
    if description or boot_description:
        frame.row(
            f" gripper link {_verdict_token(boot_description)} at boot"
            f" → {_verdict_token(description)} after"
        )
    swap_s, base_s = parse_clock(detail_of(rows, "criterion-4-clock"))
    apply_ms = parse_apply_ms(detail_of(rows, "apply-plan"))
    frame.row(
        f" clock  swap→controllers {swap_s + ' s' if swap_s else '—'}"
        f" · apply req→ans {apply_ms + ' ms' if apply_ms else '—'}"
        f" · relaunch {base_s + ' s' if base_s else '—'}"
    )
    refused = detail_of(rows, "target-stack")
    if refused is not None:
        frame.row(f" fault  {_short(refused, width - 9)}")
    revert = detail_of(rows, "revert-apply")
    if revert is not None:
        frame.row(f" revert {_short(revert, width - 9)}")
    if verdicts:
        # The helpers' own statements, kept out of the tree: a one-shot slot always reads
        # `Recreated` when it is in the affected set, while what it *said* is the interesting
        # part, and putting both in one 17-column cell truncated the fact that matters.
        # After a revert these files hold the *revert's* verdict, not the failed swap's — the
        # label says so rather than letting a green line sit under a red fault.
        heading = "helpers (post-revert)" if revert is not None else "helpers"
        frame.row(
            f" {heading} "
            + " · ".join(
                f"{name} {_short(verdicts[name], width - 31)}" for name in ("model-swap", "spawners") if name in verdicts
            )
        )

    # ── VERDICTS ───────────────────────────────────────────────────────────────────────
    frame.rule("VERDICTS (record.jsonl, newest first)")
    if not rows:
        frame.row(" no rows yet — the run has not written its record")
    for row in list(reversed(rows))[:8]:
        # No stamp is a fact too: a record written before the rows carried `at` says
        # `replay` in the header, and the rows stay unlabelled rather than showing a 00:00
        # that never happened.
        stamp = "        "
        if t0 is not None and isinstance(row.get("at"), (int, float)):
            stamp = f" {mmss(row['at'] - t0)} "
        kind = row.get("check") or row.get("measure") or "?"
        mark = "ok:true " if row.get("ok") is True else ("ok:false" if row.get("ok") is False else "measure ")
        frame.row(f"{stamp}{mark} {kind:<22} {_short(row.get('detail', ''), width - 36)}")

    return frame.close()


def assign_children(processes: dict[str, str]) -> dict[str, str]:
    """Slot → its child's pid, matched by the command each slot's configuration names.

    The grasper pair shares a launch file and differs by `side:=`; on the no-end-effector Plan
    both are `/bin/sleep infinity`, which is indistinguishable by command — so those two are
    assigned in pid order, and the row says `sleep` rather than pretending to know the side.
    """
    found: dict[str, list[str]] = {}
    for slot in SLOT_ORDER:
        pattern = SLOT_CHILD[slot][0]
        side = GRASPER_SIDE.get(slot)
        pids = []
        for pid, cmd in processes.items():
            if pattern not in cmd:
                continue
            if side and side not in cmd:
                continue
            pids.append(pid)
        found[slot] = sorted(pids, key=_pid_key)
    assigned: dict[str, str] = {}
    taken: set[str] = set()
    for slot in SLOT_ORDER:
        pids = [pid for pid in found[slot] if pid not in taken]
        if not pids and slot in GRASPER_SIDE:
            # The grasper pair's inert form on the no-end-effector Plan: two identical sleeps.
            sleeps = [
                pid
                for pid, cmd in processes.items()
                if cmd.startswith("/bin/sleep") or cmd.endswith("sleep infinity")
            ]
            pids = [pid for pid in sorted(sleeps, key=_pid_key) if pid not in taken]
        if pids:
            assigned[slot] = pids[0]
            taken.add(pids[0])
    return assigned


def _pid_key(pid: str) -> int:
    """Sort pids numerically. A panel that dies on a stray line would die mid-video."""
    try:
        return int(pid)
    except ValueError:
        return 0


def _int(text: str | None) -> int | None:
    """An integer, or None. A live run can be mid-write, and a panel that dies mid-video is
    worse than one cell reading `—`."""
    try:
        return int(str(text))
    except (TypeError, ValueError):
        return None


def _drain_line(drain: str) -> str:
    """The shutdown line, reduced to the four numbers the demo actually reads: how many slots
    were drained, how many hit the deadline, how many were destroyed early, and whether the
    barrier held. The full line is in `resident.out`; a panel row is not a log."""
    fields = dict(token.split("=", 1) for token in drain.split() if "=" in token)
    return (
        f" shutdown drained={fields.get('drained', '—')}"
        f" deadline_exhausted={fields.get('deadline_exhausted', '—')}"
        f" destroyed={int(fields.get('destroyed_after_drain', 0) or 0) + int(fields.get('destroyed_before_drain', 0) or 0)}"
        f" barrier_violations={fields.get('barrier_violations', '—')}"
    )


def _verdict_token(text: str | None) -> str:
    """`the gripper link is in /robot_description (present:1)` → `present:1`."""
    found = re.search(r"(present|absent):\d+", text or "")
    return found.group(0) if found else "—"


def _short(text: str, width: int) -> str:
    text = " ".join(str(text).split())
    if width <= 0 or len(text) <= width:
        return text
    return text[: max(width - 1, 1)] + "…"


# ---------------------------------------------------------------- entry point


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="the Cake panel: a run directory, rendered")
    parser.add_argument("--run", required=True, type=Path, help="a pal-findings/runs/cake-swap-N directory")
    parser.add_argument("--width", type=int, default=78, help="inner width in characters (default 78)")
    parser.add_argument("--watch", action="store_true", help="redraw when the run directory changes")
    parser.add_argument("--interval", type=float, default=0.4, help="seconds between polls with --watch")
    parser.add_argument("--verdict-dir", type=Path, default=None, help="read the helpers' verdicts here instead of the tar")
    parser.add_argument("--snapshot", default=None, help="a process snapshot to draw (default: the run's own choice)")
    args = parser.parse_args(argv)

    run: Path = args.run
    frame = render(run, args.width, args.verdict_dir, args.snapshot, args.watch)
    if not args.watch:
        print(frame)
        return 0

    # Live: redraw in place, and never crash on a file being written (a run that is mid-append).
    # A resize also forces a redraw: konsole re-wraps what is already on screen when the window
    # changes size, which shreds a frame that was drawn for the old width, and in watch mode the
    # next row may be a minute away. The capture driver resizes the terminal it starts, so
    # without this the video opens on a scrambled panel.
    # A resize forces redraws for the next couple of seconds, not one: the SIGWINCH arrives
    # before the terminal has finished re-flowing, so a single redraw is drawn at the old
    # geometry and then re-wrapped by the terminal — which is exactly the shredded frame the
    # first two takes opened on.
    redraw_until = [time.monotonic() + 1.0]

    def _on_resize(_signum: int, _frame: object) -> None:
        redraw_until[0] = time.monotonic() + 2.0

    signal.signal(signal.SIGWINCH, _on_resize)

    last_state = None
    try:
        while True:
            state = _fingerprint(run)
            if state != last_state or time.monotonic() < redraw_until[0]:
                last_state = state
                out = render(run, args.width, args.verdict_dir, args.snapshot, True)
                sys.stdout.write("\x1b[H\x1b[2J" + out + "\n")
                sys.stdout.flush()
            time.sleep(args.interval)
    except KeyboardInterrupt:
        return 0


def _fingerprint(run: Path) -> tuple:
    """Size and mtime of the files a frame is made of: the cheapest honest change detector."""
    if not run.exists():
        return ()
    stamps = []
    for path in sorted(run.iterdir()):
        if path.name.startswith("processes-") or path.name in {
            "record.jsonl",
            "resident.out",
            "resident.conf",
            "probe-list-slots.out",
            "slot-evidence.tar",
        }:
            try:
                info = path.stat()
            except OSError:
                continue
            stamps.append((path.name, info.st_size, int(info.st_mtime)))
    return tuple(stamps)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
