#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Runs capture.py as on a freshly installed PC: named "iterum", used by Ada, with the programs of
# the ISO in the menu and none of the test machine. Everything is done in a namespace of its own,
# so nothing on this PC changes, and its real name never gets into a public picture.
#
#   sudo CARGO_TARGET_DIR=... bash site/tools/capture.sh OUTPUT GROUP...
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
if [ -z "${ITERUM_STAGE:-}" ]; then
  exec env ITERUM_STAGE=1 ITERUM_PROFILE=release unshare --mount --uts --propagation private bash "$0" "$@"
fi
hostname iterum 2> /dev/null || echo iterum > /proc/sys/kernel/hostname
# Drawn by the processor, so that a busy or hanging graphics driver of the host doesn't matter.
[ ! -e /dev/dxg ] || mount --bind /dev/null /dev/dxg
stage=$(mktemp -d)
trap 'umount /etc/passwd /usr/share/applications 2> /dev/null || true; rm -rf --one-file-system "$stage"' EXIT
sed 's/^root:x:0:0:[^:]*:/root:x:0:0:Ada:/' /etc/passwd > "$stage/passwd"
mount --bind "$stage/passwd" /etc/passwd
mkdir "$stage/menu"
cp /usr/share/applications/firefox.desktop "$stage/menu/"
while IFS='|' read -r app name; do
  printf '[Desktop Entry]\nType=Application\nName=%s\nIcon=%s\nExec=true\n' "$name" "$app" > "$stage/menu/$app.desktop"
done << 'EOF'
org.gnome.Decibels|Music
org.gnome.Loupe|Pictures
org.gnome.TextEditor|Notes
org.gnome.Papers|Documents
org.gnome.Showtime|Videos
org.gnome.Calculator|Calculator
org.gnome.DiskUtility|Disks
EOF
mount --bind "$stage/menu" /usr/share/applications
out=$1; shift
mkdir -p "$out"
# Each group has a virtual screen of its own.
pids=()
for group in "$@"; do python3 "$here/capture.py" "$out" "$group" > "$out/$group.log" 2>&1 & pids+=($!); done
failed=0
for p in "${pids[@]}"; do wait "$p" || failed=1; done
tail -n 3 "$out"/*.log
exit $failed
