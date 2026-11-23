# The visual capture — gazebo's GUI beside the Cake panel

Owner: Adil · Layout approved 2026-11-20 (`ledger.md` D.1–D.4) · Scope: **one swap run,
A→B**, no fault run, no third end-effector value.

Three files make a video, plus one `.gitignore` convention:

| file | what it is |
| --- | --- |
| `panel.py` | the renderer: a run directory in, one frame out. Every cell comes from a file. |
| `run-demo.sh` | the driver: private X display → panel → `ffmpeg` → `run-swap.sh` → two encodes |
| `test_panel.py` | 20 assertions over the committed runs (`cake-swap-24`, `cake-swap-13`) |

```bash
./demo-b/capture/run-demo.sh                 # record the next clean swap (retries flaky takes)
./demo-b/capture/run-demo.sh --fault         # record criterion 3 (exit 6 on purpose) — a fault
                                             # take is judged on its own rows: it has no gz-witness
python3 demo-b/capture/panel.py --run pal-findings/runs/cake-swap-24 --width 82
python3 demo-b/capture/panel.py --run pal-findings/runs/cake-swap-18 --watch
python3 demo-b/capture/test_panel.py         # the panel's own suite, no docker needed
```

The committed pair is `pal-findings/runs/demo-capture-1/` (the swap working, 105 s, 1.0 MB,
filming `cake-swap-18`) and `pal-findings/runs/demo-capture-2/` (the same swap with a fault
injected, 157 s, 2.5 MB, filming `cake-swap-26`). Each run's sha256 is in its own README.

## The frame

```text
┌──────────────────────────────────────────────────────────────────────────────────┐
│ CAKE KERNEL ─ cake-swap-18 ── pal-gripper → pal-noee ── clock 02:16.2s           │
├ RESIDENT ────────────────────────────────────────────────────────────────────────┤
│ plan-resident-fork pid 65 · epoch 2 · signature_policy=require                   │
│ active plan pal-gripper b67ab230… · slots 8 · resources 8 · bindings 0           │
│ flight ring sequence 173 · transaction_state none · snapshot processes-B.txt     │
├ PROCESS TREE (fork + exec, one supervisor payload per slot) ─────────────────────┤
│ gz         1fd4b3… gen 1→1   fork 75    launch pal_gazebo  witness 172→172       │
│ rsp        8cb986… gen 1→2   fork 1564  launch rsp         Recreated             │
│ mg         dc947f… gen 1→2   fork 1568  launch move_group  Recreated             │
│ pm2        c232ed… gen 1→2   fork 1565  launch play_motion2 Recreated            │
│ gs1        b2915f… gen 1→2   fork 1567  launch grasper     Recreated             │
│ gs2        c3daf6… gen 1→2   fork 1572  launch grasper     Recreated             │
│ model-swap 64ec61… gen 1→2   exit       model_swap.py      Recreated             │
│ spawners   f02696… gen 1→2   exit       spawner_step.py    Recreated             │
│  shutdown drained=1 deadline_exhausted=7 destroyed=0 barrier_violations=0        │
├ EBR (end-effector replacement) ──────────────────────────────────────────────────┤
│ value pal-gripper → pal-noee · controllers 5/5 · plan-check ✓                    │
│ gripper link present:1 at boot → absent:0 after                                  │
│ clock  swap→controllers 18.7 s · apply req→ans 90 ms · relaunch 3.0 s            │
│ helpers model-swap ok spawned tiago-pro for no-end-effector (world qu… · spawner…│
├ VERDICTS (record.jsonl, newest first) ───────────────────────────────────────────┤
│ 02:16.2 ok:false teardown               kinds of process outliving the resident=4│
│ 01:35.9 ok:true  verdict                kept: pal-gripper -> pal-noee; gens befo…│
│ 01:35.9 measure  criterion-4-clock      apply request -> last 'Configured and ac…│
│ 01:35.9 ok:true  world-object-survived  the box is where it was left, and the wo…│
│ 01:35.0 ok:true  plan-check             4 lines; ik and plan both answered on at…│
│ 01:33.4 ok:true  description            the description answers and the gripper …│
│ 01:31.8 ok:true  controllers            active=[arm_left_controller arm_right_co…│
│ 01:30.1 ok:true  gz-witness             gzserver pid 172 -> 172: the one slot th…│
└──────────────────────────────────────────────────────────────────────────────────┘
```

That block is the panel's own output for the committed run — rerun the command above with
`--snapshot processes-B.txt` and it comes back byte for byte, including the `teardown` row that
makes the run exit 5. It is the end state; the video's last frames are the same table without
that row, because the run was still shutting down.

## Where every cell comes from

| region | file | row or field |
| --- | --- | --- |
| RESIDENT pid, epoch, digests | `resident.out` | `ready pid=`, `plan active …` |
| RESIDENT policy | `resident.conf` | `signature_policy`, `target_profile` |
| flight ring, transaction state | `probe-list-slots.out` | `flight_sequence_next`, `transaction_state` |
| tree capsule, generation, state | `probe-list-slots.out` | `slot capsule=… generation=… name=…` |
| tree child pid | `processes-{A,B,C}.txt` | the cmdline each slot's configuration names |
| gen before → after | `record.jsonl` | `snapshot-before`, `verdict` (`after=[…]`) |
| which slots changed | `record.jsonl` | `predicted` (`unchanged=[…] changed=[…]`) |
| witness pid pair | `record.jsonl` | `gz-witness` |
| controllers, description, plan check | `record.jsonl` | `controllers`, `description`, `boot-description`, `plan-check` |
| both clocks | `record.jsonl` | `criterion-4-clock`, `apply-plan` |
| helper verdicts | `slot-evidence.tar` | `child/verdicts/{model-swap,spawners}` |
| verdict strip and its clock | `record.jsonl` | the last eight rows, newest first, stamped `at` |

Nothing is polled from the container, so the panel cannot perturb a timing and a **replay of a
committed run renders the same screen it rendered live** — which is what makes a frame in the
video checkable against the record.

## Two things the panel deliberately does not do

- **It does not invent a transition.** The generation arrow is drawn only where the record
  measured it (`snapshot-before` → `verdict`). A run whose record predates that row shows the
  current generation and `not in the record` — the fault run `cake-swap-13` reverted three
  generations and would otherwise read as "nothing moved".
- **It does not put a green line under a red one.** After a revert, the helpers' verdict files
  hold the *revert's* verdict, so the row is labelled `helpers (post-revert)`.

## Why the recorder owns its X display

`ffmpeg -f x11grab` on this box's `:0` records a **black rectangle**: KWin composites XWayland
into its own scene, so the X root window holds nothing usable. Measured 2026-11-20 — a 55 s
recording of a live run came out uniformly black (`YMAX=16`, i.e. every pixel at the black
level), while the same grab of a single window did capture. `run-demo.sh` therefore starts its
own `Xvfb` and puts both panes inside it: the grab is that server's framebuffer, and the video
contains our two windows and nothing else — no notifications, no window decorations, no
desktop.

Three smaller traps, each of which cost a take:

- **`gzclient` needs the parent of the package share directories.** PAL's launch sets
  `GAZEBO_MODEL_PATH` to the package dirs themselves (`…/share/tiago_pro_description`), which
  is what the server needs; the GUI resolves the model's mesh URIs itself and finds
  `model://tiago_pro_description/…` by looking for a child of that name *inside* an entry — so
  it needs `…/share`. Without it the robot still appears, but as untextured boxes, which reads
  as "the world is empty". Measured: same world, same master, one environment variable apart.
  The viewer's own container sets `GAZEBO_MODEL_PATH=/opt/ros/humble/share` and nothing else,
  which is why it cannot simply inherit the server's environment.
- **`gzclient` creates no window until a `gzserver` exists.** With no master it sits running
  and windowless, so the viewer is started after the stack is up, never before.
- **The viewer lives in its own container, sharing only the network namespace.** It used to be
  `docker exec -d` inside the run's own container; an observer that shares the subject's pid
  space, its CPU and its memory is a participant, and the run container now carries no X mount at
  all. The one thing it does share is the network namespace, because that is where gazebo's
  transport master lives (`GAZEBO_MASTER_URI=http://127.0.0.1:11345`).
- **The panel window of the previous take must be gone before the next starts.** `xdotool search`
  does not know which take it is looking at: in one take it found the dying window, sized and
  moved that, and let the new panel map underneath gazebo — a video whose right half was black
  root. The driver now waits for no visible konsole, then searches `--onlyvisible`.
- **The viewer needs time to load the robot** (software GL, mesh links): 40 s after start the
  world was still empty, which is why `DEMO_GUI_HOLD_S` pauses before and after the swap. The
  holds cost nothing that is measured — the swap's clock starts at the apply request.
- **konsole ignores `--title`** on this box: the driver finds the panel window by class, hides
  the menubar and tabbar, and sizes the pane from the panel's character width (82 columns plus
  borders ≈ 925 px of the 1000 px pane). At 96 columns the terminal wrapped the box's own right
  border onto the next line, which reads as a broken panel.

## What the capture produces

```text
pal-findings/runs/demo-capture-N/
├── demo-capture-N.mp4   share encode — 1080p H.264, bounded to 25 MB, COMMITTED
├── README.md            the run's own citations + sha256 of both encodes, COMMITTED
├── .gitignore           keeps the master and the per-take logs out of git
└── attempt-M/           master.mkv + panel/ffmpeg/xvfb logs — on disk, NOT committed
```

**Takes are retried.** The swap has a known ~1-in-4 flake (a controller whose spawner loses the
race against a `controller_manager` still forming); the recorder is load, so it gets likelier.
A failed take is never thrown away: its record, logs and video stay in `attempt-M/`, and the
take that ends up in the share encode is the one whose record says the swap held. `--attempts 1`
records exactly one take and keeps whatever it got.

`run-swap.sh --run-dir` refuses a directory whose `record.jsonl` already exists, because one
run directory holding two runs' rows is a record that cannot be read back. The driver refuses a
`--out` that already holds a capture (an mp4 **or** an `attempt-1`) for the same reason: a rerun
would replace a failed take's evidence while its README still described it. Both guards exist
because both mistakes were made during development.

## Evidence discipline

Every fact on screen has a row in that run's `record.jsonl`, and the driver checks the two it
cannot see for itself before it writes the README: the picture must carry content and the record
must carry the row that supports the claim — a passing `gz-witness` for a clean swap, a
`target-stack` refusal plus a measured recovery for a fault run (which can never have a witness:
`run-swap.sh` skips the whole criterion block when the stack never came up). The picture check
samples **each pane separately**, because either half can carry the other: the panel is bright
text, so a whole-frame peak passes with a black world; and the world is bright chrome, so it
passes with a take that has no panel window at all. Both of those shipped a take on 2026-11-23
before the gate was split. A capture that fails either keeps its files and exits non-zero rather
than shipping a video whose claims the record does not support.

## Exit codes

| code | meaning |
| --- | --- |
| 0 | capture complete: a take held, the picture has content, the record's supporting row passed |
| 2 | usage |
| 3 | a tool or the virtual display is missing, or the picture is empty |
| 4 | no take held within `--attempts`; every take's evidence is kept |
| 5 | capture complete but the record carries no passing `gz-witness` — no claim is made |

`run-swap.sh` itself exits 0 (all criteria held, clean shutdown), **5** (the swap held, the known
teardown leak left processes — F2, an upstream drain bound) or **6** (a `--fault` run proved
criterion 3). All three are accepted here: 5 and 6 do not decide whether a swap worked.

## Known limits, stated

- **llvmpipe** software rendering: gazebo's client is slow, which is why the holds exist and why
  the recorder runs at 10 fps with `ultrafast` and two threads. Frame drops do not touch a
  criterion.
- **One run in eight** stalls ~4 s inside the transaction (O.1's open question), so every
  deadline in the demo is in seconds. A slow take is not a broken take.
- **The screen is ours, so nothing else can appear in it** — but the panel's own cursor and the
  terminal's scrollbar are in frame, because it is a terminal and hiding them would be
  dressing.
- **`gzclient` is a viewer, not a slot**: it runs in `tiago-swap-N-viewer`, a container that
  shares the run's network namespace and nothing else — no slot, no capsule, no config, no grant,
  no pid space. Stopping it is `docker rm`; the record's `viewer` row names it so the claim "this
  is the world the resident is driving" stays checkable.
