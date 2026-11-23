#!/usr/bin/env python3
"""Tests for the Cake panel, run against the runs that are already committed.

The panel is a renderer, so its tests are assertions about **what a frame says** and where
each cell comes from. They use the two reference runs as fixtures and need no docker, no ROS
and no network:

    python3 demo-b/capture/test_panel.py

What they pin, and why each one is worth a test:

  * every region of the approved layout renders, and every line is the same width (a panel
    whose right border wanders is the first thing a viewer notices on video);
  * criterion 1's row shows the *same* pid twice (`gzserver 170 -> 170`) — the demo's headline
    claim, read from the committed record rather than retyped;
  * the generation column shows `1→2` only where the record measured it, and `not in the
    record` where an older run never wrote the row — a fault run that reverted must not be
    able to read as "nothing moved";
  * the `--fault` run's panel names the injected check and the revert, and labels the
    helpers' verdicts `post-revert` (those files hold the revert's verdict, not the swap's);
  * the slot table in the panel still matches `demo-b/cake/src/pal.rs` — a slot rename that
    forgets the panel would otherwise mislabel the demo silently.
"""

from __future__ import annotations

import json
import re
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
EXCHANGE = HERE.parent.parent
sys.path.insert(0, str(HERE))

import panel  # noqa: E402  (the module under test, next door)

RUNS = EXCHANGE / "pal-findings" / "runs"
CLEAN = RUNS / "cake-swap-24"
FAULT = RUNS / "cake-swap-13"
PAL_RS = EXCHANGE / "demo-b" / "cake" / "src" / "pal.rs"


def frame_of(run: Path, width: int = 78) -> str:
    return panel.render(run, width, None, None, False)


def rows_of(run: Path) -> list[dict]:
    return [json.loads(line) for line in (run / "record.jsonl").read_text().splitlines() if line.strip()]


def match(pattern: str, text: str) -> re.Match[str]:
    """A match, or a test failure that names the pattern it could not find."""
    found = re.search(pattern, text)
    if found is None:
        raise AssertionError(f"{pattern!r} not found in {text!r}")
    return found


def plan_slot_order(source: str) -> list[str]:
    """The slot names of `SlotSet::new(…)`'s `vec![…]`, in declaration order.

    Each entry is one of `gz`, `gate("mg", …)`, `grasper("gs1", "right")` or a variable like
    `model_swap`; the name is the entry's first string literal, else its first identifier. The
    split is depth-aware because an entry's arguments contain commas of their own.
    """
    # The TIAGo table specifically: `probe_set` builds another `SlotSet` earlier in the file (the
    # placement probe's three slots), and reading its vector would test the wrong table.
    try:
        body = source[source.index("pub fn pal_set("):]
    except ValueError as missing:
        raise AssertionError("pal_set is not in pal.rs any more") from missing
    body = body[body.index("SlotSet::new("):]
    body = body[body.index("vec!["):]
    parts: list[str] = []
    current: list[str] = []
    depth = 0
    in_string = False
    for char in body:
        if char == '"':
            in_string = not in_string
        elif not in_string:
            if char == "[":
                depth += 1
                if depth == 1:
                    current = []
                    continue
            elif char in "({":
                depth += 1
            elif char in ")}":
                depth -= 1
            elif char == "]":
                depth -= 1
                if depth == 0:
                    parts.append("".join(current))
                    break
            elif char == "," and depth == 1:
                parts.append("".join(current))
                current = []
                continue
        current.append(char)
    names: list[str] = []
    for part in parts:
        quoted = re.search(r'"([\w-]+)"', part)
        if quoted:
            names.append(quoted.group(1))
            continue
        bare = re.search(r"[A-Za-z_][\w]*", part)
        if bare:
            names.append(bare.group(0).replace("_", "-"))
    return names


class TheFrameIsWellFormed(unittest.TestCase):
    """A misaligned border is the one defect a viewer cannot help noticing."""

    def test_every_line_is_the_same_width(self) -> None:
        for run in (CLEAN, FAULT):
            with self.subTest(run=run.name):
                widths = {len(line) for line in frame_of(run).splitlines()}
                self.assertEqual(len(widths), 1, f"ragged frame: widths {sorted(widths)}")

    def test_a_narrow_width_still_closes_its_rules(self) -> None:
        widths = {len(line) for line in frame_of(CLEAN, width=44).splitlines()}
        self.assertEqual(len(widths), 1, f"ragged frame at width 44: {sorted(widths)}")

    def test_all_four_regions_are_present(self) -> None:
        frame = frame_of(CLEAN)
        for title in ("RESIDENT", "PROCESS TREE", "EBR", "VERDICTS"):
            self.assertIn(title, frame)

    def test_every_slot_of_the_plan_is_drawn_once(self) -> None:
        frame = frame_of(CLEAN)
        for slot in panel.SLOT_ORDER:
            with self.subTest(slot=slot):
                drawn = [line for line in frame.splitlines() if re.search(rf"^│ {re.escape(slot)} +", line)]
                self.assertEqual(len(drawn), 1, f"{slot} drawn {len(drawn)} times")


class TheCleanRunSaysWhatTheRecordSays(unittest.TestCase):
    """Every asserted string is derived from the committed record, not retyped here."""

    def setUp(self) -> None:
        self.frame = frame_of(CLEAN)
        self.rows = rows_of(CLEAN)

    def test_the_witness_pid_comes_from_the_gz_witness_row(self) -> None:
        detail = next(r["detail"] for r in self.rows if r.get("check") == "gz-witness")
        before, after = match(r"gzserver pid (\d+) -> (\d+)", detail).groups()
        self.assertIn(f"witness {before}→{after}", self.frame)

    def test_the_transaction_row_is_the_record_s(self) -> None:
        """The EBR strip must carry the engine's own milliseconds, not a plausible number.

        The frame shows `apply req→ans <ms> ms` (the full detail is too long for the cell), so
        the needle is built from the record's number and asserted against the frame **alone** —
        an earlier version appended the needle to the haystack, which passes even when the frame
        is empty.
        """
        detail = next(r["detail"] for r in self.rows if r.get("check") == "apply-plan")
        ms = match(r"COMPLETED in (\d+)ms", detail).group(1)
        self.assertIn(f"apply req→ans {ms} ms", self.frame)

    def test_generations_come_from_the_verdict_row(self) -> None:
        verdict = next(r["detail"] for r in self.rows if r.get("check") == "verdict")
        after = panel.parse_gens(verdict)
        before = panel.parse_gens(next(r["detail"] for r in self.rows if r.get("check") == "snapshot-before"))
        self.assertIn("gen 1→2", self.frame)
        self.assertEqual(before["gz"], 1)
        self.assertEqual(after["gz"], 1, "the witness must not advance")
        self.assertEqual(after["rsp"], 2)

    def test_the_controllers_count_comes_from_the_controllers_row(self) -> None:
        detail = next(r["detail"] for r in self.rows if r.get("check") == "controllers")
        active = match(r"active=\[([^\]]*)\]", detail).group(1).split()
        expected = match(r"expected=\[([^\]]*)\]", detail).group(1).split()
        self.assertIn(f"controllers {len(active)}/{len(expected)}", self.frame)

    def test_the_swap_clock_is_the_measure_row(self) -> None:
        measure = next(r for r in self.rows if r.get("measure") == "criterion-4-clock")
        seconds = match(r"=\s*([0-9.]+) s;", measure["detail"]).group(1)
        self.assertIn(f"swap→controllers {seconds} s", self.frame)

    def test_the_resident_identity_is_read_from_its_own_log(self) -> None:
        self.assertIn("signature_policy=require", self.frame)
        self.assertIn("epoch 2", self.frame)


class TheFaultRunCannotReadAsACleanOne(unittest.TestCase):
    """Criterion 3's run: a named fault, a revert, and no green line pretending otherwise."""

    def setUp(self) -> None:
        self.frame = frame_of(FAULT)
        self.rows = rows_of(FAULT)

    def test_the_injected_check_is_named_on_the_panel(self) -> None:
        self.assertIn("fault", self.frame)
        self.assertIn("criterion_three_absent_cont", self.frame)

    def test_the_revert_row_is_shown(self) -> None:
        self.assertIn("revert", self.frame)
        self.assertIn("forward transaction", self.frame)

    def test_helpers_are_labelled_post_revert(self) -> None:
        self.assertIn("helpers (post-revert)", self.frame)

    def test_a_run_without_measured_generations_says_so(self) -> None:
        self.assertIn("not in the record", self.frame)
        self.assertNotIn("gen 1→2", self.frame)


class ThePanelTracksTheSlotTable(unittest.TestCase):
    """`pal.rs` is the source of truth for what a slot's child is; the panel mirrors it."""

    def test_every_child_pattern_appears_in_pal_rs(self) -> None:
        source = PAL_RS.read_text()
        for slot, (pattern, _label) in panel.SLOT_CHILD.items():
            with self.subTest(slot=slot):
                self.assertIn(pattern, source, f"panel label for {slot} is not in {PAL_RS.name}")

    def test_the_slot_order_is_the_plans_order(self) -> None:
        self.assertEqual(plan_slot_order(PAL_RS.read_text()), panel.SLOT_ORDER)

    def test_the_grasper_sides_are_the_plans_sides(self) -> None:
        """`gs1`/`gs2` share one launch file and differ only by `side:=`; a swap in `pal.rs`
        would make the panel label the two graspers' pids the wrong way round, which no other
        test would catch.

        `pal.rs` interpolates the side (`format!("side:={side}")`), so the literal string is
        never in the file — the fact is the call, `grasper("gs1", "right")`.
        """
        source = PAL_RS.read_text()
        plan = dict(re.findall(r'grasper\("(\w+)",\s*"(\w+)"\)', source))
        self.assertTrue(plan, f"no grasper(…) calls in {PAL_RS.name}")
        panel_sides = {slot: side.split(":=")[1] for slot, side in panel.GRASPER_SIDE.items()}
        self.assertEqual(plan, panel_sides)


class TheClockIsNotInvented(unittest.TestCase):
    """The stamps are the record's own; a record without them renders no clock, not a zero."""

    def test_a_record_without_stamps_says_replay(self) -> None:
        self.assertIn("replay", frame_of(CLEAN))

    def test_a_record_with_stamps_renders_elapsed_time(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            run = Path(tmp) / "cake-swap-99"
            run.mkdir()
            base = 1_795_124_100.0
            lines = [
                {"at": base, "check": "predicted", "ok": True, "detail": "unchanged=[gz ] changed=[rsp ]"},
                {"at": base + 12.4, "check": "gz-witness", "ok": True, "detail": "gzserver pid 7 -> 7"},
            ]
            (run / "record.jsonl").write_text("\n".join(json.dumps(line) for line in lines) + "\n")
            frame = panel.render(run, 78, None, None, False)
            self.assertIn("clock 00:12.4s", frame)
            self.assertIn("00:12.4", frame.split("VERDICTS")[1])

    def test_a_half_written_last_line_does_not_crash_the_panel(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            run = Path(tmp) / "cake-swap-98"
            run.mkdir()
            (run / "record.jsonl").write_text(
                json.dumps({"at": 1.0, "check": "predicted", "ok": True, "detail": "unchanged=[gz ]"}) + "\n"
                + '{"at":2.0,"check":"verdict","ok":tr'
            )
            frame = panel.render(run, 78, None, None, True)
            self.assertIn("PREDICTED".lower(), frame.lower())

    def test_an_empty_run_directory_renders_instead_of_failing(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            frame = panel.render(Path(tmp) / "not-yet", 78, None, None, True)
            self.assertIn("CAKE KERNEL", frame)
            self.assertIn("no rows yet", frame)


if __name__ == "__main__":
    unittest.main(verbosity=2)
