#!/usr/bin/python3
"""A stand-in for PAL's controller launch: prints readiness lines, then holds.

It exists so `tests/test_helpers.py` can drive `spawner_step.py` through its whole
control flow on a host with no ROS, no container and no gazebo. The line it prints is
the one `controller_manager`'s spawner prints, colour codes and all
(`spawner.py:272-278`), because the parser under test reads the *name* out of it and a
plain line would not have caught the ANSI problem.

usage: fake_launch.py --names a,b,c [--delay 0.2] [--hang] [--grandchild] [--exit N]
       [--never a,b]
"""

from __future__ import annotations

import argparse
import subprocess
import sys
import time


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--names", default="")
    parser.add_argument("--never", default="", help="controllers that are configured but never arrive")
    parser.add_argument("--delay", type=float, default=0.05)
    parser.add_argument("--hang", action="store_true")
    parser.add_argument("--grandchild", action="store_true")
    parser.add_argument("--exit", type=int, default=0)
    args = parser.parse_args()

    grandchildren = []
    if args.grandchild:
        grandchildren.append(subprocess.Popen(["sleep", "300"]))  # noqa: S603,S607
        print(f"launch: started grandchild {grandchildren[0].pid}", flush=True)

    never = {name.strip() for name in args.never.split(",") if name.strip()}
    for name in [part.strip() for part in args.names.split(",") if part.strip()]:
        if name in never:
            print(
                f"[INFO] [spawner_{name}]: waiting for service "
                "/controller_manager/list_controllers to become available",
                flush=True,
            )
            continue
        time.sleep(args.delay)
        print(
            f"[INFO] [spawner_{name}]: \x1b[92mConfigured and activated \x1b[1m{name}\x1b[0m",
            flush=True,
        )

    if args.hang:
        while True:
            time.sleep(0.2)
    return args.exit


if __name__ == "__main__":
    sys.exit(main())
