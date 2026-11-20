# AGENTS.md — working rules for this repository

This is a working set for one deliverable: the PAL Robotics demo (TIAGo Pro public simulation), Demo A
(one block per end effector) and Demo B (swap the end effector as a checked, reversible transaction).
Read `README.md` for the map and `PAL Robotics demo roadmap.pdf` for the commitments.

## Ground rules

- **Never commit or push unprompted.** Present the diff and the verification, then stop. Only an explicit
  "go" authorises a commit *and* a push for that step. Every approved step boundary ends with both.
- **No history rewrite.** No `--amend`, no force-push. Get the message right up front.
- **One commit per coherent change set.** Do not split the same work across commits.
- **`pal-findings/repos/` is untracked on purpose** (upstream clones, nested git repos). Do not add it.

## Evidence discipline

Every claim in this repository is one of four kinds, and says which:

| Label | Meaning | Required form |
| --- | --- | --- |
| **measured** | we ran it and recorded the output | cite the file under `runs/` or the probe that produced it |
| **documented** | PAL's own docs or published files say so | cite the exact page path (`docs.pal-robotics.com/sdk-dev/…`) or repo file |
| **derived** | follows from the two above by counting or reading code | cite the count and the command |
| **unverified** | needs the real robot, a live container or PAL to settle | mark `[unverified]` inline and list it as an open question |

Rules that follow from this:

- Never upgrade a documented claim to a measured one by phrasing. "The docs describe no rollback" ≠ "there
  is no rollback".
- Negative claims (no signature, no audit record, no auto-restart) are stated as **"0 hits across N pages
  swept"** or **"absent from the format"**, with the sweep recorded — never as an unqualified absence.
- Two claims were retracted in Phase 0 rather than quietly kept ("no `gzserver` ever spawned";
  "`move_group` segfaults on clean shutdown"). If a number can't be reproduced, say so in the note.

## Writing conventions

- Findings docs in `pal-findings/`: verdict or claim at the top, then evidence tables, then what it changes.
  Short declarative headings; no marketing.
- Prefer a table to prose when the content is a matrix (requirement × capability × evidence).
- ASCII diagrams for structure (routes, slots, fan-out, before/after) — inside the same document, never as
  a separate attachment.
- Every doc carries a date and an owner. Dated material goes in `lab-notes/`; durable conclusions get
  promoted into `pal-findings/`.
- For a stakeholder-facing answer, the document **is** the email (subject + body + diagrams inline, ~2-minute
  read). Raw evidence stays in its own file.

## Layout

```text
README.md                     map of the folder
AGENTS.md                     this file
lab-notes/                    dated working notes, one per session
pal-findings/                 durable findings + evidence
  runs/                       raw probe output (per end-effector value)
  share/                      package share content lifted from the image
  repos/                      upstream PAL clones — untracked
tiago-pro-sim/                navigation-launch workaround for the public image
demo-a/                       Demo A: end-effector blocks and the mapping
```

## Probes and reproduction

- Probes re-exec into a throwaway container from `palrobotics/public-simulation-humble-public`
  (`sha256:aa5929b4…91d1715`); never mutate the image under test.
- Run from the host: `pal-findings/test-ee.sh <ee_value> <tag> [uptime_seconds]`, then read
  `runs/<tag>/meta.txt` — `verdict`, `controllers_active`, `errors_pre_shutdown`, `orphans_at_sample`.
- Health is read from state, not logs: a healthy run emits ~40 `Error: … not known to the URDF` lines that
  are not `[ERROR]`-tagged, and a clean shutdown emits `exit code -2` deaths. Neither `grep ERROR` nor
  "no 'error' substring" is a signal.
- Timing claims need repeated runs (min-of-N); single short runs are call-overhead noise.

## Scope

- In scope: x86-64 and Raspberry Pi 5 hosts; public simulation; Demo A declaration + Demo B transaction.
- Out of scope: physical gripper hot-plug over EtherCAT, over-the-air delivery, real hardware.

## PAL demo findings that change what you build (migrated 2026-11-20)

Full detail, verbatim, in ``notes/exchange-memory-2026-11-20.md` (platform vault)`.

- **In-place model swap is viable** — `delete_entity` + `spawn_entity` leaves
  gzserver's PID unchanged (62 -> 62) and re-creates `/controller_manager`
  inside that process; ~25–30 s vs ~110 s to steady state for a relaunch. But it
  only works as an activation step inside a gz slot whose config does NOT change:
  a config change forces a new generation (CAKE-UPD-002) which Recreates gzserver.
- **PAL Module Manager is the real-robot boot supervisor and is absent from the
  public sim.** It covers stop/start/restart of a named list, dependency-ordered
  start and graceful stop; it has no derived affected set, no pre-flight refusal,
  no post-start health predicate, no rollback and no transaction record.
- **A Cake transaction is stop-then-start at the child**, never two live children
  (overlap 0/8). The gap is the child's SIGTERM->exit latency (3–25 ms), the start
  wave forks in one loop (0.0–0.1 ms), apply-plan request->answer is 55–77 ms. One
  run in eight stalled ~4.1 s between last retire and first create, so readiness
  deadlines must be SECONDS, not milliseconds.
- **"Spawned" is not "healthy".** ~1 in 4 swaps loses a controller whose spawner
  sits on "waiting for service /controller_manager/list_controllers" with no error
  and no exit — steps need a DEADLINE, not an exit code.
- **Never `strace -f` the resident**: the supervisor's per-instance poll loops
  turn it into a ptrace storm (one attempt hung a traced resident for 44 min).
  Have the CHILD stamp its own times into a file and time the apply around the
  admin request.
- The six upstream PAL clones live in `pal-findings/repos/` (branch humble-devel);
  `tiago_pro_gazebo` is INSIDE `tiago_pro_simulation`, and the SRDF collision files
  and `motion_planner_*.yaml` are generated, not hand-maintained.
