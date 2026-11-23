#!/usr/bin/env bash
# D.3 — the visual capture: gazebo's GUI on the left, the Cake panel on the right, one video.
#
# **A private X server, not the desktop.** `ffmpeg -f x11grab` on this box's `:0` records a black
# rectangle: KWin composites XWayland into its own scene, so the X root window holds nothing
# usable (measured 2026-11-20 — a 55 s recording of a live run came out uniformly black, while
# the same grab of a single window did capture). So the driver starts its own `Xvfb` display and
# puts both panes inside it: the grab is then that server's framebuffer — deterministic, with no
# desktop notifications, no window decorations, and nothing else on screen.
#
# What happens in one take, and why each step is where it is:
#
#   1. `Xvfb :N -screen 0 2560x1440x24 -ac` — the display both panes live on (`-ac` because it is
#      ours and reachable only through `/tmp/.X11-unix`);
#   2. the panel in an **X11** terminal (`QT_QPA_PLATFORM=xcb`): a Wayland-native window is
#      invisible to `xdotool`, and there is no window manager here to place it for us;
#   3. `ffmpeg -f x11grab` starts **before** the run, so the video contains the boot as well as
#      the swap — the point is that the same stack was there before and after;
#   4. `demo-b/run-swap.sh` runs with `DEMO_GUI=1 --run-dir …` on that display: it starts
#      `gzclient` beside the resident (a viewer, not a slot) and writes its evidence where the
#      panel is looking. A watcher moves gazebo's window into the left pane when it appears;
#   5. the recording is cut and checked for **content** — a black take is a failed take (the
#      first real capture looked fine, encoded fine, and showed nothing at all).
#
# **Takes are retried, and each one is kept.** The swap has a known ~1-in-4 flake (a controller
# whose spawner loses the race against a `controller_manager` still forming — FINDING-swap-clock,
# F1); on a loaded machine it is likelier, and the recorder is load. A failed take is not thrown
# away: its record, logs and video move to `attempt-N/`, and the run that ends up in the share
# encode is the one whose record says the swap held. `--attempts 1` records exactly one take and
# keeps whatever it got.
#
# The swap's exit code is *not* the capture's verdict: 0 and 5 are both "the swap held" (5 adds
# the known teardown leak, F2), and a `--fault` run exits 6 on purpose.
#
# usage: ./demo-b/capture/run-demo.sh [--out N] [--swap-run N] [--fault] [--screen WxH]
#                                     [--seconds N] [--attempts N] [--hold S]
#
#   --out N        target `pal-findings/runs/demo-capture-N` instead of the next free number
#   --swap-run N   start at `pal-findings/runs/cake-swap-N` instead of the next free number
#                  (a retry takes the following number, so no take ever shares a directory)
#   --fault        record the criterion-3 fault run (exit 6) instead of the clean swap
#   --screen WxH   virtual display size (default 2048x1152; the panes split it 51:49, sized so
#                  the panel's 82-column box does not wrap — see PANEL_COLS below)
#   --seconds N    stop each take after N seconds (a safety net for an unattended run)
#   --attempts N   takes to try before giving up (default 3)
#
# Exit codes: 0 the capture is complete and its assertions hold · 2 usage · 3 a tool or the
# virtual display is missing · 4 no take produced a swap the record could vouch for · 5 the
# capture completed but the picture or a citation did not survive the checks (files are kept).
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
EXCHANGE="$(cd "$HERE/../.." && pwd)"
RUNS="$EXCHANGE/pal-findings/runs"
IMAGE="${SWAP_IMAGE:-palrobotics/public-simulation-humble-public:latest}"

OUT_N=""
SWAP_RUN=""
FAULT=0
SCREEN_SIZE="2048x1152"
MAX_SECONDS=0
ATTEMPTS=3
# The viewer needs time on each side of the swap, or the video shows a screen that is still
# loading meshes in both states (measured: 40 s after gzclient started, the world was empty).
HOLD=40
while [ $# -gt 0 ]; do
    case "$1" in
        --out) OUT_N="${2-}"; shift 2 ;;
        --swap-run) SWAP_RUN="${2-}"; shift 2 ;;
        --fault) FAULT=1; shift ;;
        --screen) SCREEN_SIZE="${2-}"; shift 2 ;;
        --seconds) MAX_SECONDS="${2-}"; shift 2 ;;
        --attempts) ATTEMPTS="${2-}"; shift 2 ;;
        --hold) HOLD="${2-}"; shift 2 ;;
        # Up to the last comment line, not a fixed range: the block grows, and a range that
        # overshoots ends `--help` with the script's own `set -euo pipefail`.
        -h | --help) sed -n '2,/^set -euo/{/^set -euo/q;p;}' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "usage: ./demo-b/capture/run-demo.sh [--out N] [--swap-run N] [--fault] [--screen WxH] [--seconds N] [--attempts N] [--hold S]" >&2; exit 2 ;;
    esac
done

say() { printf '%s\n' "$*"; }
die() { say "ERROR: $*" >&2; exit 3; }

# Every numeric option reaches arithmetic (`$((SWAP_RUN + 1))` on a retry); under `set -u` a
# non-number there aborts with "unbound variable" long after the container has started.
case "${SWAP_RUN:-0}" in '' | *[!0-9]*) echo "ERROR: --swap-run wants a number, not '$SWAP_RUN'" >&2; exit 2 ;; esac
case "${OUT_N:-0}" in '' | *[!0-9]*) echo "ERROR: --out wants a number, not '$OUT_N'" >&2; exit 2 ;; esac
case "${ATTEMPTS:-0}" in '' | *[!0-9]*) echo "ERROR: --attempts wants a number, not '$ATTEMPTS'" >&2; exit 2 ;; esac

# --- 0. what the capture needs, named before anything starts ---------------------------
for tool in docker ffmpeg ffprobe xdotool Xvfb konsole python3 xdpyinfo pgrep; do
    command -v "$tool" >/dev/null 2>&1 || die "$tool is not on PATH"
done
docker image inspect "$IMAGE" >/dev/null 2>&1 || die "image $IMAGE is not present; pull it first"

SW="${SCREEN_SIZE%x*}"
SH="${SCREEN_SIZE#*x}"
# The panel is drawn at a fixed character width and konsole's default font measures ~11 px per
# column, so the pane is sized from the panel rather than from taste: 82 columns plus the two
# borders is 84 ≈ 925 px, which leaves the 1000 px pane a margin. Both earlier tries were sized
# by guesswork and the terminal wrapped the box's own right border onto the next line ("spa /
# wner…"), which reads as a broken panel.
PANEL_COLS=82
LEFT_W=$((SW * 51 / 100))
RIGHT_W=$((SW - LEFT_W))

if [ -z "$OUT_N" ]; then
    OUT_N=1
    while [ -e "$RUNS/demo-capture-$OUT_N" ]; do OUT_N=$((OUT_N + 1)); done
fi
OUT="$RUNS/demo-capture-$OUT_N"
# A named --out may already hold a take, and a second run written into the same directory silently
# replaces the video while leaving the previous take's `attempt-*` beside it — one directory then
# claims two runs. (Learned by doing it: a re-recording overwrote the artefact it was meant to
# improve, and the record the README cited was no longer the record of the video.)
if [ -e "$OUT/demo-capture-$OUT_N.mp4" ] || [ -e "$OUT/attempt-1" ]; then
    echo "ERROR: $OUT already holds a capture (mp4 or attempt-1) — pick a free --out" >&2
    exit 2
fi
mkdir -p "$OUT"
if [ -z "$SWAP_RUN" ]; then
    SWAP_RUN=1
    while [ -e "$RUNS/cake-swap-$SWAP_RUN" ]; do SWAP_RUN=$((SWAP_RUN + 1)); done
fi

XVFB_PID=""
FFMPEG_PID=""
WATCHER_PID=""
PANEL_PID=""
SWAP_JOB=""
cleanup() {
    local status=$?
    [ -n "$FFMPEG_PID" ] && kill -INT "$FFMPEG_PID" 2>/dev/null && wait "$FFMPEG_PID" 2>/dev/null || true
    # The swap runs in the background so this shell can watch for the viewer; a driver that dies
    # mid-take must take it down, or `run-swap.sh` (and its container) outlive the video.
    [ -n "$SWAP_JOB" ] && kill "$SWAP_JOB" 2>/dev/null || true
    [ -n "$WATCHER_PID" ] && kill "$WATCHER_PID" 2>/dev/null || true
    [ -n "$PANEL_PID" ] && kill "$PANEL_PID" 2>/dev/null || true
    # The virtual display goes last and unconditionally: a leftover Xvfb holds a display number,
    # and the next capture would have to find a different one.
    [ -n "$XVFB_PID" ] && kill "$XVFB_PID" 2>/dev/null || true
    exit "$status"
}
trap cleanup EXIT INT TERM

say "=== capture $OUT_N  (virtual screen $SCREEN_SIZE, panes ${LEFT_W}x${SH} | ${RIGHT_W}x${SH})"
say "    out:       $OUT"
say "    takes:     up to $ATTEMPTS, starting at cake-swap-$SWAP_RUN"

# --- 1. a display of our own ------------------------------------------------------------
DISPLAY_NUM=95
while [ -e "/tmp/.X11-unix/X$DISPLAY_NUM" ] || pgrep -f "Xvfb :$DISPLAY_NUM " >/dev/null 2>&1; do
    DISPLAY_NUM=$((DISPLAY_NUM + 1))
done
VDISPLAY=":$DISPLAY_NUM"
say ""
say "--- starting Xvfb on $VDISPLAY"
Xvfb "$VDISPLAY" -screen 0 "${SCREEN_SIZE}x24" -ac -nolisten tcp > "$OUT/xvfb.log" 2>&1 &
XVFB_PID=$!
READY=0
for _ in $(seq 1 100); do
    if xdpyinfo -display "$VDISPLAY" >/dev/null 2>&1; then READY=1; break; fi
    kill -0 "$XVFB_PID" 2>/dev/null || break
    sleep 0.1
done
[ "$READY" -eq 1 ] || { cat "$OUT/xvfb.log" >&2 || true; die "Xvfb did not come up on $VDISPLAY"; }
# Every child from here on draws into that display: the panel, the container's gzclient and the
# recorder. `XAUTHORITY` is cleared on purpose — `-ac` means this display has no access control,
# and a cookie for the desktop's own display would only confuse the container.
export DISPLAY="$VDISPLAY"
unset XAUTHORITY

# The brightest pixel in one frame, at an exact timestamp — the "is there a picture" check.
# Exactness matters: with `-ss` before `-i` ffmpeg starts at the previous keyframe, and two
# samples a minute apart came back with identical statistics, which looked like a frozen file.
# Extracting the frame first and measuring the still is the combination that agreed with the
# frames it was measuring.
frame_peak() {
    # `$3` is the pane: `left` (the world) or `right` (the panel), never the whole frame. A
    # whole-frame peak passes when *either* half carries something, which is how both failures
    # got past this gate on 2026-11-23: the panel is bright text, so a black world passed; and the
    # world is bright chrome, so a take with no panel window at all passed too (the konsole of the
    # previous take was still the one `xdotool` found, the new one mapped under gazebo, and the
    # right half was the black root). Each pane is measured on its own.
    local png crop
    png="$(mktemp --suffix=.png)"
    case "${3:-left}" in
        left)  crop="${LEFT_W}:${SH}:0:0" ;;
        right) crop="${RIGHT_W}:${SH}:${LEFT_W}:0" ;;
        *)     echo "frame_peak: unknown pane '${3}'" >&2; return 1 ;;
    esac
    ffmpeg -hide_banner -loglevel error -y -ss "$2" -i "$1" -frames:v 1 -vf "crop=$crop" "$png"
    ffmpeg -hide_banner -nostats -i "$png" -vf "signalstats,metadata=print" -f null - 2>&1 |
        sed -nE 's/.*lavfi\.signalstats\.YMAX=([0-9.]+).*/\1/p' | head -1
    rm -f "$png"
}

# --- one take: panel, recorder, swap, cut ----------------------------------------------
# Sets TAKE_RC (the swap's exit code), TAKE_MASTER and TAKE_SWAP_DIR for the caller.
take() {
    local n="$1"
    local dir="$OUT/attempt-$n"
    mkdir -p "$dir"
    TAKE_SWAP_DIR="$RUNS/cake-swap-$SWAP_RUN"
    TAKE_MASTER="$dir/master.mkv"

    say ""
    say "--- take $n: $TAKE_SWAP_DIR"
    # The previous take's konsole must be gone before this one starts: `xdotool search` does not
    # know which take it is looking at, and on 2026-11-23 (fault take 2) it found the dying window,
    # sized and moved that, and let the new panel map underneath gazebo — a take with a black
    # right pane that the gate then accepted.
    for _ in $(seq 1 50); do
        [ -z "$(xdotool search --onlyvisible --class konsole 2>/dev/null || true)" ] && break
        sleep 0.1
    done
    QT_QPA_PLATFORM=xcb konsole --hide-menubar --hide-tabbar --geometry 118x70+0+0 -e \
        bash -lc "python3 '$HERE/panel.py' --run '$TAKE_SWAP_DIR' --watch --width $PANEL_COLS; sleep 2" \
        > "$dir/panel.log" 2>&1 &
    PANEL_PID=$!
    # Found by **class**: konsole ignores `--title` here (measured — `xdotool search --name`
    # finds nothing, `search --class konsole` finds it), and on a private display the class is
    # unambiguous. The menubar and tabbar are hidden for the same reason: chrome is a fifth of
    # the picture and nobody needs it on video.
    local wins=""
    for _ in $(seq 1 150); do
        wins="$(xdotool search --onlyvisible --class konsole 2>/dev/null | tr '\n' ' ' || true)"
        [ -n "$wins" ] && break
        sleep 0.2
    done
    if [ -n "$wins" ]; then
        for wid in $wins; do
            xdotool windowsize "$wid" "$RIGHT_W" "$SH" >/dev/null 2>&1 || true
            xdotool windowmove "$wid" "$LEFT_W" 0 >/dev/null 2>&1 || true
        done
        say "    panel window(s) $wins at ${LEFT_W},0 (${RIGHT_W}x${SH})"
    else
        say "    WARNING: no konsole window on $VDISPLAY — see $dir/panel.log"
    fi

    # 10 fps, `ultrafast`, two threads: the encoder shares the machine with the simulation, and
    # contention is what the first GUI take died of (the boot's spawners lost the race against a
    # controller_manager still forming).
    local limit=()
    [ "$MAX_SECONDS" -gt 0 ] && limit=(-t "$MAX_SECONDS")
    start_recorder() {
        ffmpeg -hide_banner -loglevel warning -y \
            -f x11grab -framerate 10 -video_size "$SCREEN_SIZE" -draw_mouse 0 -i "$VDISPLAY" \
            "${limit[@]}" \
            -c:v libx264 -preset ultrafast -crf 18 -threads 2 -pix_fmt yuv420p \
            "$TAKE_MASTER" > "$dir/ffmpeg.log" 2>&1 &
        FFMPEG_PID=$!
        sleep 2
        kill -0 "$FFMPEG_PID" 2>/dev/null || die "ffmpeg could not start (see $dir/ffmpeg.log)"
    }

    # The world's window appears when the stack is up, ~40 s in: move it into the left pane as
    # soon as it exists. Without a window manager there is nobody else to place it. The same
    # poll decides when to start recording — a take that starts at t=0 spends its first 40 s
    # filming an empty pane beside a live panel, which is what the first committed encode did.
    (
        for _ in $(seq 1 900); do
            for wid in $(xdotool search --name '^Gazebo' 2>/dev/null || true); do
                xdotool windowsize "$wid" "$LEFT_W" "$SH" 2>/dev/null || true
                xdotool windowmove "$wid" 0 0 2>/dev/null || true
            done
            sleep 1
        done
    ) > "$dir/watcher.log" 2>&1 &
    WATCHER_PID=$!

    local args=(--run-dir "$TAKE_SWAP_DIR")
    [ "$FAULT" -eq 1 ] && args+=(--fault)
    # The swap runs in the background and writes its own log, so this shell is free to watch for
    # the viewer. `|| rc=$?` rather than `echo $?`: this file runs under `set -e`, and a bare
    # failing command would end the subshell before the code was written — which is how three
    # good takes were each reported as `exit 1`.
    local before
    # `|| true` because `xdotool search` exits 1 when nothing matches, and under
    # `set -o pipefail` that status survives the pipe into `wc` and takes the script with it.
    before=$(xdotool search --name '^Gazebo' 2>/dev/null | wc -l || true)
    (
        rc=0
        DEMO_GUI=1 DEMO_GUI_HOLD_S="$HOLD" "$EXCHANGE/demo-b/run-swap.sh" "${args[@]}" \
            > "$dir/swap.log" 2>&1 || rc=$?
        echo "$rc" > "$dir/swap.rc"
    ) &
    local swap_job=$!
    SWAP_JOB="$swap_job"
    local waited=0
    while [ "$waited" -lt 150 ]; do
        # A window counts only if it is **new**: the previous take's `gzclient` is still mapped
        # for a moment after its container goes, and matching that made the next take start
        # recording one second in.
        local now
        now=$(xdotool search --name '^Gazebo' 2>/dev/null | wc -l || true)
        [ "$now" -gt "$before" ] && break
        kill -0 "$swap_job" 2>/dev/null || break
        sleep 1
        waited=$((waited + 1))
    done
    # Place the window and let it settle before recording: the watcher moves it within a second
    # or so, and the first frames of a take that starts immediately show gazebo at its default
    # size with the splash over it.
    # Frame the robot. Gazebo's default camera puts a whole world in the pane and the robot is
    # a small figure in it, while the one thing the left pane has to show is the end effector.
    # The wheel zooms towards the camera's target (no click, so nothing in the scene is
    # selected), and the pointer is parked afterwards: `-draw_mouse 0` hides the cursor but does
    # not stop it hovering over the viewport.
    for wid in $(xdotool search --name '^Gazebo' 2>/dev/null || true); do
        xdotool windowsize "$wid" "$LEFT_W" "$SH" >/dev/null 2>&1 || true
        xdotool windowmove "$wid" 0 0 >/dev/null 2>&1 || true
        xdotool mousemove --sync "$((LEFT_W / 2))" "$((SH / 2))" >/dev/null 2>&1 || true
        xdotool click --repeat 8 --delay 150 4 >/dev/null 2>&1 || true
    done
    xdotool mousemove --sync "$((LEFT_W + RIGHT_W / 2))" "$((SH - 60))" >/dev/null 2>&1 || true
    sleep 3
    say "    recording starts after ${waited}s (the viewer's window; a black take is worse than a late one)"
    start_recorder

    wait "$swap_job" || true
    SWAP_JOB=""
    TAKE_RC="$(cat "$dir/swap.rc" 2>/dev/null || echo 1)"

    kill -INT "$FFMPEG_PID" 2>/dev/null || true
    wait "$FFMPEG_PID" 2>/dev/null || true
    FFMPEG_PID=""
    kill "$WATCHER_PID" 2>/dev/null || true
    WATCHER_PID=""
    kill "$PANEL_PID" 2>/dev/null || true
    PANEL_PID=""
    # The panel is a konsole process; give it a moment to release the display before the next.
    sleep 1
    say "    take $n: swap exit $TAKE_RC, $(du -h "$TAKE_MASTER" 2>/dev/null | cut -f1) recorded"
}

# A take is usable when the swap's own record vouches for it: exit 0/5 (the swap held, with or
# without the known teardown leak) or 6 (a fault run proving criterion 3), a master that is not
# empty, and the row that supports the claim the panel makes on screen. Which row that is depends
# on what was asked for: a clean run must carry a passing `gz-witness`, and a **fault run cannot**
# — `run-swap.sh` skips the whole criterion block when the stack never came up, so a fault record
# has no witness row at all (measured: `cake-swap-13`). Requiring it unconditionally meant
# `--fault` could never keep a take and always ended in exit 4.
usable() {
    local master="$1" rc="$2" swap_dir="$3"
    case "$rc" in
        0 | 5 | 6) ;;
        *) return 1 ;;
    esac
    [ -s "$master" ] || return 1
    [ -f "$swap_dir/record.jsonl" ] || return 1
    if [ "$FAULT" -eq 1 ]; then
        # A fault take is proven by its **own** rows, which are the mirror of a clean run's: the
        # injected `target-stack` check failed, and the recovery was measured (`revert-apply`,
        # `reverted`). Its `verdict` row is `ok:false` by design — it summarises a failed swap
        # that was rolled back — so requiring a passing verdict here would reject every good
        # fault take. (That is exactly `run-swap.sh`'s exit-6 rule; this mirrors it rather than
        # inventing a second one.)
        grep -q '"check":"target-stack","ok":false' "$swap_dir/record.jsonl" || return 1
        grep -q '"check":"revert-apply","ok":true' "$swap_dir/record.jsonl" || return 1
        grep -q '"check":"reverted","ok":true' "$swap_dir/record.jsonl" || return 1
    else
        grep -q '"check":"gz-witness","ok":true' "$swap_dir/record.jsonl" || return 1
        grep -q '"check":"verdict","ok":true' "$swap_dir/record.jsonl" || return 1
    fi
}

KEPT=""
KEPT_RC=""
KEPT_SWAP_DIR=""
for n in $(seq 1 "$ATTEMPTS"); do
    # Each take takes the next *free* number: a directory that already exists belongs to a
    # committed run (or to an earlier take), and `run-swap.sh --run-dir` refuses to write into
    # a record that is already there — which is the guard, but a retry should not spend a take
    # finding that out.
    while [ -e "$RUNS/cake-swap-$SWAP_RUN" ]; do SWAP_RUN=$((SWAP_RUN + 1)); done
    take "$n"
    if usable "$TAKE_MASTER" "$TAKE_RC" "$TAKE_SWAP_DIR"; then
        KEPT="$TAKE_MASTER"
        KEPT_RC="$TAKE_RC"
        KEPT_SWAP_DIR="$TAKE_SWAP_DIR"
        say "    take $n held — this is the take the video will cite"
        break
    fi
    say "    take $n did not hold (exit $TAKE_RC) — kept at $OUT/attempt-$n, trying again"
done
[ -n "$KEPT" ] || { say ""; say "no take held in $ATTEMPTS attempt(s); evidence kept in $OUT"; exit 4; }

# --- 2. the picture has to contain something ------------------------------------------
say ""
say "--- checking the picture"
DURATION="$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$KEPT" | cut -d. -f1)"
MID=$((DURATION / 2))
LATE=$((DURATION * 4 / 5))
PEAK_MID="$(frame_peak "$KEPT" "$MID" left)"
PEAK_LATE="$(frame_peak "$KEPT" "$LATE" left)"
PANEL_MID="$(frame_peak "$KEPT" "$MID" right)"
PANEL_LATE="$(frame_peak "$KEPT" "$LATE" right)"
say "    ${DURATION}s · world peak luma at ${MID}s=${PEAK_MID:-?} at ${LATE}s=${PEAK_LATE:-?}"
say "        panel peak luma at ${MID}s=${PANEL_MID:-?} at ${LATE}s=${PANEL_LATE:-?} (an all-black frame peaks at 16)"
PICTURE=0
for value in "$PEAK_MID" "$PEAK_LATE" "$PANEL_MID" "$PANEL_LATE"; do
    case "$value" in
        '' | *[!0-9.]*) say "    could not measure the picture (peak '$value')"; PICTURE=1; continue ;;
    esac
    awk -v v="$value" 'BEGIN { exit (v > 90 ? 0 : 1) }' ||
        { say "    peak luma $value: that pane carries nothing"; PICTURE=1; }
done
[ "$PICTURE" -eq 0 ] || die "the recording is empty — a pane carries nothing on $VDISPLAY"

# --- 3. two encodes: one to share, one to keep ----------------------------------------
SHARE="$OUT/demo-capture-$OUT_N.mp4"
SHARE_LIMIT_MB=25
encode_share() {
    local crf="$1" width="$2"
    ffmpeg -hide_banner -loglevel warning -y -i "$KEPT" \
        -vf "scale=${width}:-2:flags=lanczos" -c:v libx264 -preset slow -crf "$crf" \
        -pix_fmt yuv420p -movflags +faststart -an "$SHARE" >> "$OUT/ffmpeg.log" 2>&1
}
size_mb() { echo $(( $(stat -c %s "$1") / 1024 / 1024 )); }
say ""
say "--- encoding the share copy (1080p, bounded to ${SHARE_LIMIT_MB} MB)"
encode_share 24 1920
SHARE_MB="$(size_mb "$SHARE")"
if [ "$SHARE_MB" -gt "$SHARE_LIMIT_MB" ]; then
    say "    1080p/crf24 was ${SHARE_MB} MB; re-encoding at crf 30"
    encode_share 30 1920
    SHARE_MB="$(size_mb "$SHARE")"
fi
if [ "$SHARE_MB" -gt "$SHARE_LIMIT_MB" ]; then
    say "    still ${SHARE_MB} MB; falling back to 1440 wide"
    encode_share 28 1440
    SHARE_MB="$(size_mb "$SHARE")"
fi
# The bound is a promise in three places (this script, the capture README, D.4 in the ledger), so
# exhausting the ladder is a failure, not a footnote: a 25 MB share copy was the requirement.
[ "$SHARE_MB" -le "$SHARE_LIMIT_MB" ] ||
    die "the share encode is ${SHARE_MB} MB after every fallback; the bound is ${SHARE_LIMIT_MB} MB"

# --- 4. what the capture claims, checked against the record ---------------------------
say ""
say "--- what the run says (the video cites this file, so it is checked, not asserted)"
RECORD="$KEPT_SWAP_DIR/record.jsonl"
[ -f "$RECORD" ] || die "the kept take has no record at $RECORD"
# What the record must carry for this *kind* of capture to be believable. A clean swap has to
# have kept the out-of-set process alive (`gz-witness`); a fault run never reaches that check at
# all — `run-swap.sh` skips the whole criteria block when the stack refused — so demanding it here
# would refuse every good fault take (measured 2026-11-23: a proven fault run, exit 6, was kept
# and then declared a failed capture because of this line).
GZ_OK=false
if [ "$FAULT" -eq 1 ]; then
    if grep -q '"check":"target-stack","ok":false' "$RECORD" \
        && grep -q '"check":"revert-apply","ok":true' "$RECORD" \
        && grep -q '"check":"reverted","ok":true' "$RECORD"; then GZ_OK=true; fi
elif grep -q '"check":"gz-witness","ok":true' "$RECORD"; then GZ_OK=true; fi
# The swap's own seconds: the first `= X s;` in the measure row is the swap, the second is the
# relaunch baseline. Reading the other one quotes the baseline as the swap's clock — which is
# what an earlier draft of this driver did.
CLOCK="$(sed -nE 's/.*criterion-4-clock","detail":"[^"]*=[[:space:]]*([0-9.]+) s;.*/\1/p' "$RECORD" | head -1)"
WITNESS="$(sed -nE 's/.*"check":"gz-witness","ok":true,"detail":"(gzserver pid [0-9]+ -> [0-9]+).*/\1/p' "$RECORD" | head -1)"
TEARDOWN="$(grep -o '"check":"teardown","ok":[a-z]*' "$RECORD" | head -1 || true)"
STREAM="$(ffprobe -v error -select_streams v:0 -show_entries stream=width,height -of csv=p=0 "$SHARE" 2>&1 | head -1 || true)"

# Read the controller counts out of the record instead of asserting them: the boot count is not
# in `record.jsonl` at all (only the post-swap `active=`/`expected=` lists are), so a template
# that printed "7 -> 5" was quoting a number no file supports.
CONTROLLERS="$(sed -nE 's/.*"check":"controllers","ok":(true|false),"detail":"active=\[([^]]*)\] expected=\[([^]]*)\].*/\2|\3/p' "$RECORD" | head -1)"
ACTIVE_N=""; EXPECTED_N=""
if [ -n "$CONTROLLERS" ]; then
    ACTIVE_N="$(printf '%s' "${CONTROLLERS%%|*}" | wc -w)"
    EXPECTED_N="$(printf '%s' "${CONTROLLERS##*|}" | wc -w)"
fi
VIEWER="$(sed -nE 's/.*"detail":"(gzclient pid [0-9]+).*/\1/p' "$RECORD" | head -1)"
if [ "$FAULT" -eq 1 ]; then
    say "    the fault:            $(sed -nE 's/.*"check":"target-stack","ok":false,"detail":"([^"]*)".*/\1/p' "$RECORD" | head -1)"
    say "    the recovery:         $(sed -nE 's/.*"check":"reverted","ok":true,"detail":"([^"]*)".*/\1/p' "$RECORD" | head -1)"
else
    say "    gz-witness:           ${WITNESS:-missing}"
    say "    swap clock:           ${CLOCK:-—} s"
fi
say "    teardown row:         ${TEARDOWN:-—}"
say "    share encode:         ${SHARE_MB} MB · ${STREAM} · ${DURATION}s"
say "    master:               $(du -h "$KEPT" | cut -f1)"

MASTER_SHA="$(sha256sum "$KEPT" | cut -d' ' -f1)"
SHARE_SHA="$(sha256sum "$SHARE" | cut -d' ' -f1)"
{
    echo "# demo-capture-$OUT_N"
    echo
    echo "Recorded $(date -u '+%Y-%m-%d %H:%M UTC') · virtual screen $SCREEN_SIZE · 10 fps"
    echo
    echo "The run on screen is \`pal-findings/runs/$(basename "$KEPT_SWAP_DIR")/\` — every fact in"
    echo "the panel comes from that directory, so the video can be checked against the record."
    echo "The panes are drawn on a private \`Xvfb\` display by \`demo-b/capture/run-demo.sh\`; the"
    echo "desktop's X root is not capturable on KWin/Wayland (see that script's header)."
    echo
    echo "| file | size | sha256 |"
    echo "| --- | --- | --- |"
    echo "| \`demo-capture-$OUT_N.mp4\` (share, committed) | ${SHARE_MB} MB | \`$SHARE_SHA\` |"
    echo "| \`master.mkv\` of $(basename "$(dirname "$KEPT")") (full quality, NOT committed) | $(du -h "$KEPT" | cut -f1) | \`$MASTER_SHA\` |"
    echo
    echo "| claim on screen | the row it comes from |"
    echo "| --- | --- |"
    echo "| the transaction committed | \`record.jsonl\` → \`apply-plan\` |"
    if [ -n "$WITNESS" ]; then
        echo "| gzserver's pid did not move | \`record.jsonl\` → \`gz-witness\`: ${WITNESS} |"
    fi
    echo "| the affected set was derived | \`record.jsonl\` → \`predicted\`, \`verdict\` |"
    if [ -n "$CONTROLLERS" ]; then
        echo "| controllers ${ACTIVE_N}/${EXPECTED_N} after the swap | \`record.jsonl\` → \`controllers\` |"
    fi
    if [ "$FAULT" -eq 1 ]; then
        echo "| the injected check failed, and the record names it | \`record.jsonl\` → \`target-stack\` |"
        echo "| the revert recovered the previous end effector | \`record.jsonl\` → \`revert-apply\`, \`reverted\` |"
        echo "| nothing outside the affected set was disturbed | \`record.jsonl\` → \`reverted\`: gzserver's pid |"
    else
        echo "| the gripper link left the description | \`record.jsonl\` → \`description\` |"
        echo "| the swap's own clock | \`record.jsonl\` → \`criterion-4-clock\`: ${CLOCK:-—} s |"
    fi
    if [ -n "$VIEWER" ]; then
        echo "| the viewer is not a slot | \`record.jsonl\` → ${VIEWER} |"
    fi
    if [ "$FAULT" -eq 1 ]; then
        echo "| the stack refused and nothing moved | \`record.jsonl\` → \`target-stack\`, \`reverted\` |"
    fi
    echo
    echo "Swap exit code: **$KEPT_RC** (0 or 5 = the swap held; 6 = a fault run proving criterion 3)."
} > "$OUT/README.md"

say ""
say "--- files"
say "    share:  $SHARE  (${SHARE_MB} MB, sha256 ${SHARE_SHA:0:16}…)"
say "    master: $KEPT (kept out of git; path and sha256 are in README.md)"
say "    record: $RECORD"

if [ "$GZ_OK" != true ]; then
    say ""
    if [ "$FAULT" -eq 1 ]; then
        say "the record does not carry the fault run's own rows (target-stack failed, revert-apply and"
        say "reverted passed) — the video is kept, the claim is not made"
    else
        say "the record does not carry a passing gz-witness row — the video is kept, the claim is not made"
    fi
    exit 5
fi
say ""
say "capture complete ($OUT)"
exit 0
