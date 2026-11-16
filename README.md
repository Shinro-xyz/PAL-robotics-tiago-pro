# exchange

Working set for the PAL Robotics demo (TIAGo Pro public simulation).
Remote: `git@github.com:Shinro-xyz/PAL-robotics-tiago-pro.git` (branch `main`).

## Map

| Path | What it is |
| --- | --- |
| `PAL Robotics demo roadmap.pdf` | the roadmap this work is measured against (21 Oct 2026) |
| `ledger.md` | the standing plan and its status: what is done, what Demo B needs next, step by step |
| `pal-findings/` | Phase 0/1 findings, evidence and probes — see its own docs below |
| `tiago-pro-sim/` | the navigation-launch workaround for the public image (bug report + patch + runners) |
| `demo-a/` | Demo A: the counted Allegro change set, the end-effector block, the mapping and gaps |
| `lab-notes/` | dated working notes, one per session; durable conclusions get promoted into `pal-findings/` |
| `parked/` | side work that is not this deliverable (a Pi extension for Cake); ignored on purpose, stays on disk |
| `AGENTS.md` | working rules: commit protocol, evidence labels, writing conventions |
| `bug-report-pal-tiago-pro-nav.md`, `tiago-pro-sim/navigation_public_sim.launch.py.diff` / `.fixed` | that bug, as reported to PAL |

## `pal-findings/`

| File | Question it answers |
| --- | --- |
| `FINDINGS-phase0.md` | what the public image actually does, measured (4 end-effector values, failures, debris) |
| `takeaways-phase0.md` | the claims we are prepared to defend, with the rebuttal each invites |
| `ALLEGRO-provenance.md` | where Allegro support exists across the public repos, and where it stops |
| `G0-ANSWER-2026-10-28.md`, `G0-cake-transaction-gap.md` | the G0 answer: can a Cake transaction cover a set of ROS 2 processes |
| `MODULE-MANAGER-coverage.md` | what PAL's Module Manager already covers, and what it does not (Phase 1, action #8b) |
| `BASELINE-relaunch-2026-10-29.md` | how long a cold relaunch takes, min-of-3, on two clocks — criterion 4's reference |
| `SWAP-REHEARSAL-2026-10-29.md` | Demo B's path walked by hand, both directions, before Cake exists |
| `TIMING-swap-vs-relaunch.md` | criterion 4: swap and relaunch on one clock, the per-stage breakdown, and one swap that failed |
| `EMAIL-2026-10-29-pal.md` | the one-page answer sent to PAL on the end-effector surface |
| `ISSUE-tiago_pro_mujoco-wrist.md` | upstream issue text for the MuJoCo wrist |
| `runs/` | raw probe output, one directory per end-effector value (logs, URDF, TF, controllers) |
| `test-ee.sh`, `test-swap.sh`, `probe-*.sh` | the probes that produced `runs/` (re-run from the host) |
| `timing-report.py`, `swap-timing.py` | the two timers that read `runs/` and print criterion 4's numbers |
| `share/` | package `share/` content lifted out of the image (URDF/xacro/launch/YAML, meshes) |
| `repos/` | shallow clones of the public PAL repos — **not tracked**, cloneable from upstream |

## Reproducing

Probes re-exec into a throwaway container from `palrobotics/public-simulation-humble-public`; see
`pal-findings/runs/README.txt` for the image digest, the exact command and the per-run field list.
