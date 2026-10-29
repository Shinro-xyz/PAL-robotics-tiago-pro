#!/usr/bin/env bash
# Apply the navigation_public_sim.launch.py fix into a RUNNING PAL public-sim
# container. Re-run this after any `docker rm` of the container.
#
# What it fixes (tiago_pro_gazebo 1.14.1, as shipped in the public image):
#   1. navigation_public_sim.launch.py uses LaunchConfiguration('base_type')
#      without declaring it          -> "launch configuration 'base_type' does not exist"
#   2. its PythonExpression yields 'omni_base'_2dnav  -> SyntaxError
#   3. the params_file pathspec cannot survive include_scoped_launch_py_description
#      (GroupAction(forwarding=False) clears the scope and lifts nested
#      LaunchConfigurations into the reset dict -> self-reference)
#
# Upstream fixed this in commit e2ef69cca, first released in tiago_pro_gazebo
# 1.18.0. The image ships 1.14.1, so until PAL republishes it this stays needed.
set -euo pipefail

CONTAINER="${1:-pal_docker}"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SRC="$HERE/navigation_public_sim.launch.py.fixed"
DST=/opt/ros/humble/share/tiago_pro_gazebo/launch/navigation_public_sim.launch.py

[ -f "$SRC" ] || { echo "ERROR: missing $SRC" >&2; exit 1; }
docker inspect "$CONTAINER" >/dev/null 2>&1 || { echo "ERROR: no container '$CONTAINER'" >&2; exit 1; }
[ "$(docker inspect -f '{{.State.Running}}' "$CONTAINER")" = "true" ] \
  || { echo "ERROR: container '$CONTAINER' is not running (docker start -ai $CONTAINER)" >&2; exit 1; }

# one-time backup of the file as shipped
docker exec "$CONTAINER" test -f "$DST.orig" >/dev/null 2>&1 \
  || docker exec "$CONTAINER" cp -a "$DST" "$DST.orig"

docker cp "$SRC" "$CONTAINER:$DST"
docker exec "$CONTAINER" python3 -c "import ast,sys; ast.parse(open('$DST').read())" \
  || { echo "ERROR: patched file has a syntax error, restoring" >&2
       docker exec "$CONTAINER" cp -a "$DST.orig" "$DST"; exit 1; }

echo "OK: patched $CONTAINER:$DST"
echo "    backup of shipped file: $DST.orig"
echo
echo "then, inside the container:"
echo "  source /opt/ros/humble/setup.bash"
echo "  ros2 launch tiago_pro_gazebo tiago_pro_gazebo.launch.py navigation:=True world_name:=small_office is_public_sim:=True"
