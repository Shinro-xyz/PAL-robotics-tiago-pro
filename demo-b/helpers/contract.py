"""The swap helpers' shared contract: verdict files, deadlines, and one line of ROS output.

Three helpers implement the order the engine does not provide
(`../DESIGN-swap-ordering.md`): `model_swap.py` waits for the description, then
deletes and respawns the model; `spawner_step.py` waits for that verdict, loads the
controllers and bounds them; `gated_launch.py` waits for the spawners' verdict and
then becomes PAL's launch.

They talk through **files in a shared directory**, which is the one inelegance the
design names. Two properties make that safe, and both are here rather than repeated:

**A verdict is stale unless it was written after the reader started.** Every child of
one transaction is forked in the same millisecond wave, so the verdict file from the
*previous* swap is sitting there when the next one starts. A reader that accepted it
would start `move_group` against a world that is about to be replaced. So a reader
records its own start time and refuses any verdict whose mtime is earlier; the
producer's write therefore has to be the thing that satisfies it, which is exactly the
causal order wanted. That is `VerdictReader`.

**A write is atomic.** A reader must never see half a line. `write` goes to a
temporary file in the same directory, `fsync`s, and `rename`s over the target — one
`rename` on one filesystem, so a reader sees the old file or the new one.

Deadlines are monotonic (`time.monotonic`), never wall clock: the wall clock can step
under a VM suspend and a deadline that moved with it would be a deadline that never
fires. Freshness is the one place wall clock is used, because mtime is wall clock; the
two never meet.
"""

from __future__ import annotations

import contextlib
import os
import re
import sys
import time
from pathlib import Path

#: How far before a reader's own start a verdict may still count. Covers the
#: difference between "the reader started" and "the filesystem stamped the write" on
#: a loaded host, and nothing more: a verdict from a previous transaction is seconds
#: to minutes older and is always refused.
STALE_TOLERANCE_S = 0.5

#: `\x1b[1m` and friends. `controller_manager`'s spawner wraps the controller name in
#: colour codes (`spawner.py:272-278`), so a parser that reads the name has to strip
#: them; a parser that only counts the phrase does not, and that difference is why
#: the rehearsal's count worked and a set comparison would not have.
ANSI = re.compile(r"\x1b\[[0-9;]*m")

#: `Configured and activated <name>`, and the group form
#: `Configured and activated all the parsed controllers list : ['a', 'b']!`.
ACTIVATED = re.compile(r"Configured and activated (?!all the parsed)(\S+)")
ACTIVATED_GROUP = re.compile(r"Configured and activated all the parsed controllers list : \[(.*)\]")

#: The ROS log stamp a line carries, `[1732021234.567890123]`, in seconds since the epoch.
#: This is criterion 4's **instrument**: the relaunch baseline reads the same stamp off the
#: same `Configured and activated` line (`../pal-findings/timing-report.py`), so a swap timed
#: to this stamp is measured on one clock with the 4.5 s / 3.0 s baseline — not against a
#: poller, which the baseline found runs 3.4–4.0 s late.
LOG_STAMP = re.compile(r"\[(\d{10}(?:\.\d+)?)\]")


def log_stamp(line: str) -> float | None:
    """The line's own ROS timestamp, or `None` when it carries none.

    Only the first bracketed epoch is read: a logged command line inside the message could
    carry another, and the header's is the one the process stamped. A header that matches the
    shape but does not parse is `None`, not an exception: this is an instrument, and a step
    should not die because a log line was malformed.
    """
    match = LOG_STAMP.search(line)
    if match is None:
        return None
    try:
        return float(match.group(1))
    except ValueError:
        return None


class Timeout(Exception):
    """A bounded wait ran out. The message says what was being waited for."""


def strip_ansi(text: str) -> str:
    """The line without its colour codes, so a name can be read out of it."""
    return ANSI.sub("", text)


def deadline(seconds: float) -> float:
    """A monotonic instant `seconds` from now."""
    return time.monotonic() + float(seconds)


def remaining(at: float) -> float:
    """Seconds left before `at`, never negative."""
    return max(0.0, at - time.monotonic())


def expired(at: float) -> bool:
    """Whether `at` has passed."""
    return remaining(at) <= 0.0


def verdict_path(verdict_dir: str | Path, name: str) -> Path:
    """Where the verdict of the step `name` lives."""
    return Path(verdict_dir) / name


def write(verdict_dir: str | Path, name: str, ok: bool, detail: str) -> Path:
    """Publish one verdict atomically: `ok <detail>` or `fail <detail>`.

    The `ok`/`fail` word is first so a reader that only needs the decision does not
    parse further; `detail` is free text that a record can quote, and it is what
    criterion 3 needs ("name the failed check").

    Returns the path written, so a caller's own log can say where it put it.

    A directory that cannot be written is a deployment fault and is named as one:
    this helper's whole job is that file, so continuing without it would leave a
    reader waiting for a verdict nobody intends to write. The message carries the
    path and the OS error rather than a traceback, because the module's log keeps the
    lines a child writes and a traceback is thirty of them.
    """
    target = verdict_path(verdict_dir, name)
    body = f"{'ok' if ok else 'fail'} {detail}\n"
    temporary = target.with_name(target.name + f".tmp.{os.getpid()}")
    try:
        target.parent.mkdir(parents=True, exist_ok=True)
        with open(temporary, "w", encoding="utf-8") as handle:
            handle.write(body)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temporary, target)
    except OSError as error:
        with contextlib.suppress(OSError):
            temporary.unlink()
        raise SystemExit(
            f"{os.path.basename(sys.argv[0])}: cannot publish the verdict for '{name}' "
            f"at {target}: {error}"
        ) from error
    return target


def read_verdict(path: str | Path) -> tuple[bool, str] | None:
    """Parse one verdict file, with no freshness judgement.

    Freshness is [`VerdictReader`]'s job and needs the reader's start time; this is the
    parse alone, so a caller that already knows *which* file it means — a record
    exporter, a test — can read it without inventing a clock.

    A file whose first word is neither `ok` nor `fail` is a producer bug and is refused
    rather than guessed at.
    """
    try:
        text = Path(path).read_text(encoding="utf-8").strip()
    except OSError:
        return None
    word, _, detail = text.partition(" ")
    if word not in {"ok", "fail"}:
        return None
    return word == "ok", detail


class VerdictReader:
    """Reads a step's verdict, refusing anything older than this reader.

    Construct it as the first thing a child does; `not_before` is the instant the
    consumer started, and it is the only anti-staleness device in the contract.
    """

    def __init__(self, verdict_dir: str | Path, name: str, not_before: float | None = None) -> None:
        self.path = verdict_path(verdict_dir, name)
        self.name = name
        self.not_before = time.time() if not_before is None else not_before

    def read(self) -> tuple[bool, str] | None:
        """The verdict, or `None` if absent or stale.

        A file whose first word is neither `ok` nor `fail` is a bug in a producer and
        is refused rather than guessed at, with the same `None` a stale file gets —
        the caller's deadline is the thing that turns that into a named failure.
        """
        try:
            stat = self.path.stat()
        except FileNotFoundError:
            return None
        if stat.st_mtime < self.not_before - STALE_TOLERANCE_S:
            return None
        return read_verdict(self.path)

    def wait(self, until: float, poll_s: float = 0.05) -> tuple[bool, str]:
        """The verdict, waiting until `until` (a `deadline()` instant).

        Raises [`Timeout`] naming the step and the file, because a helper that exits
        on a timeout has to say which verdict it never saw.
        """
        while True:
            found = self.read()
            if found is not None:
                return found
            left = min(poll_s, remaining(until))
            if left <= 0.0:
                raise Timeout(
                    f"no verdict from '{self.name}' at {self.path} since this step started "
                    f"({time.time() - self.not_before:.1f} s ago)"
                )
            time.sleep(left)


def controller_names(line: str) -> list[str]:
    """Every controller name a spawner line announces, without its colour codes."""
    plain = strip_ansi(line)
    group = ACTIVATED_GROUP.search(plain)
    if group:
        return [part.strip().strip("'\"") for part in group.group(1).split(",") if part.strip()]
    single = ACTIVATED.search(plain)
    if single:
        return [single.group(1).strip("'\"")]
    return []


def env(name: str) -> str:
    """A required environment value, named in the refusal.

    The configuration is this process's only input (`argv` and `env` are the whole
    of it), so a missing key is an authoring error in the slot table and not a
    runtime condition to be defaulted around.
    """
    value = os.environ.get(name)
    if value is None or value == "":
        raise SystemExit(f"{os.path.basename(sys.argv[0])}: {name} is required in this slot's configuration")
    return value


def env_seconds(name: str) -> float:
    """A required deadline in seconds, refusing a value that is not a number.

    `float()` on an unchecked string inside a helper is a traceback in the module's
    log and a step that never reports — the worst of both, because the deadline is
    the thing that was supposed to bound it.
    """
    raw = env(name)
    try:
        seconds = float(raw)
    except ValueError:
        seconds = -1.0
    if not seconds > 0.0:
        raise SystemExit(
            f"{os.path.basename(sys.argv[0])}: {name}='{raw}' is not a positive number of seconds"
        )
    return seconds


def env_int(name: str) -> int:
    """A required integer, with the same refusal by name."""
    raw = env(name)
    try:
        return int(raw)
    except ValueError as error:
        raise SystemExit(
            f"{os.path.basename(sys.argv[0])}: {name}='{raw}' is not an integer"
        ) from error


def env_seconds_or(name: str, default: float) -> float:
    """An optional deadline in seconds: `default` when the key is absent, else validated.

    Present-but-wrong is a refusal rather than a fallback, because a caller that wrote
    `SPAWN_DEADLINE_S=ninety` meant something and a default would hide it.
    """
    if not os.environ.get(name):
        return default
    return env_seconds(name)
