#!/bin/sh
# Runs `ferrobridge_demo check` inside PX4 SITL, without a simulator.
#
#   demo/px4/check.sh <PX4 build directory>     (e.g. ~/PX4-Autopilot/build/px4_sitl_default)
set -eu

build=$(cd "${1:?the PX4 build directory is missing}" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cat > "$work/rcS" <<'RCS'
#!/bin/sh
. px4-alias.sh
ferrobridge_demo check && echo "ferrobridge_demo: passed"
shutdown
RCS

cd "$work"
PX4_SIM_MODEL=none "$build/bin/px4" -d -s "$work/rcS" "$build/etc" | tee "$work/output.txt"
grep -q "ferrobridge_demo: passed" "$work/output.txt"
