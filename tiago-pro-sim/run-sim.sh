#!/usr/bin/env bash
# Start (or restart) the PAL TIAGo Pro public-simulation container with a
# working X cookie, so gzclient and rviz2 can actually open windows.
#
# Why this exists: the image's /gosu_entrypoint.sh only auto-detects
# $LOCAL_XDG_RUNTIME_DIR/gdm/Xauthority and $LOCAL_XDG_RUNTIME_DIR/.mutter-Xwaylandauth.*
# On KDE Plasma / KWin Wayland the cookie is $XDG_RUNTIME_DIR/xauth_XXXXXX, which
# matches neither, so XAUTHORITY is never exported and gzclient dies with
# "Authorization required, but no authorization protocol specified" (exit -6).
set -euo pipefail

CONTAINER="${CONTAINER:-pal_docker}"
IMAGE="${IMAGE:-palrobotics/public-simulation-humble-public}"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# Pick the live X cookie for the current Wayland session.
XAUTH_PATH="$(find "$XDG_RUNTIME_DIR" -maxdepth 2 \
  \( -name 'xauth_*' -o -name '.mutter-Xwaylandauth.*' -o -path '*/gdm/Xauthority' \) \
  -printf '%T@ %p\n' 2>/dev/null | sort -rn | head -1 | cut -d' ' -f2-)"
if [ -z "${XAUTH_PATH:-}" ]; then
  echo "ERROR: no X authority file found under $XDG_RUNTIME_DIR" >&2
  exit 1
fi
XAUTH_NAME="$(basename "$XAUTH_PATH")"
echo "using XAUTHORITY=/tmp/local-xdg-runtime/$XAUTH_NAME"

if docker ps -a --format '{{.Names}}' | grep -qx "$CONTAINER"; then
  echo "removing existing container '$CONTAINER' (files in ~/exchange are safe)"
  docker rm -f "$CONTAINER" >/dev/null
fi

# Optional GPU accel (Intel Arc): uncomment the two lines below.
# Without them Gazebo renders with Mesa llvmpipe -> roughly 0.8x real time.
# RENDER_GID="$(getent group render | cut -d: -f3)"
#   --device /dev/dri --group-add "$RENDER_GID"

docker run -dit --name "$CONTAINER" \
  --device /dev/video0:/dev/video0 \
  --env DISPLAY \
  --env LOCAL_XDG_RUNTIME_DIR=/tmp/local-xdg-runtime \
  --volume "$XDG_RUNTIME_DIR:/tmp/local-xdg-runtime:ro" \
  --volume /tmp/.X11-unix:/tmp/.X11-unix:rw \
  --env "XAUTHORITY=/tmp/local-xdg-runtime/$XAUTH_NAME" \
  --env QT_X11_NO_MITSHM=1 \
  --volume "$HOME/exchange:/home/user/exchange" \
  "$IMAGE" bash >/dev/null

# Apply the navigation patch BEFORE handing over the shell. Doing this from the
# host avoids the trap where re-running this script recreates the container and
# silently discards a patch that was applied inside it.
"$HERE/apply-fix.sh" "$CONTAINER" >/dev/null

echo "container '$CONTAINER' ready and patched"
[ "${NO_ATTACH:-0}" = "1" ] && exit 0

exec docker attach "$CONTAINER"
