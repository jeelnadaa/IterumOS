#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Builds the IterumOS ISO.
#
#   sudo bash image/build.sh [--quick] [--out FOLDER]
#
# --quick compresses less: faster to build, larger file. For testing only.
# Needs Arch Linux prepared with tools/setup-dev.sh. On Windows, from the
# project folder:  wsl -d archlinux -u root -- bash image/build.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(dirname "$here")
out=$repo/image/out
export ITERUM_ZSTD_LEVEL=15
while [ $# -gt 0 ]; do
  case $1 in
    --quick) ITERUM_ZSTD_LEVEL=1 ;;
    --out) out=$2; shift ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
  esac
  shift
done
[ "$(id -u)" = 0 ] || { echo "Run this as root: it installs packages into the image." >&2; exit 1; }
command -v mkarchiso > /dev/null || { echo "archiso is missing. Run tools/setup-dev.sh first." >&2; exit 1; }

# A dated build gives the same version every time it is built from one commit.
if [ -z "${SOURCE_DATE_EPOCH:-}" ]; then
  SOURCE_DATE_EPOCH=$(git -c safe.directory='*' -C "$repo" log -1 --format=%ct 2> /dev/null || date +%s)
fi
export SOURCE_DATE_EPOCH

# Work on a Linux disk. Windows folders seen from WSL lose Linux permissions.
work=$(mktemp -d /var/tmp/iterum-iso.XXXXXX)
trap 'rm -rf --one-file-system "$work"' EXIT
profile=$work/profile
cp -r --no-preserve=mode,ownership "$here/profile" "$profile"
root=$profile/airootfs

snapshot=$(tr -d '[:space:]' < "$here/snapshot")
sed "s#@SNAPSHOT@#$snapshot#" "$here/pacman.conf.in" > "$work/fast.conf"
grep -v '^CacheServer' "$work/fast.conf" > "$profile/pacman.conf"

# Download everything first. The fast mirror only keeps current versions, so
# files that are no longer there come from the archive on the next attempt.
mapfile -t packages < <(sed 's/#.*//; /^[[:space:]]*$/d' "$profile/packages.x86_64")
mkdir -p "$work/db"
fetch() { pacman --config "$1" --dbpath "$work/db" -Syw --noconfirm "${packages[@]}"; }
fetch "$work/fast.conf" || fetch "$profile/pacman.conf" || fetch "$profile/pacman.conf"

python3 "$repo/boot/build.py" --out "$root/usr/share/plymouth/themes/iterum"
mkdir -p "$root/home/live"
ln -sf ../run/systemd/resolve/stub-resolv.conf "$root/etc/resolv.conf"
ln -sf /usr/share/zoneinfo/UTC "$root/etc/localtime"

# "unit target" turns a service on. "unit -alias" adds a D-Bus alias.
units=$root/etc/systemd/system
while read -r unit target; do
  case $unit in '' | '#'*) continue ;; esac
  case $target in
    -*) mkdir -p "$units"; ln -sf "/usr/lib/systemd/system/$unit" "$units/${target#-}" ;;
    *) mkdir -p "$units/$target.wants"; ln -sf "/usr/lib/systemd/system/$unit" "$units/$target.wants/$unit" ;;
  esac
done < "$here/services"

mkdir -p "$out"
mkarchiso -v -w "$work/build" -o "$work/out" "$profile"
iso=$(ls "$work"/out/*.iso)
mv "$iso" "$out/"
name=$(basename "$iso")
(cd "$out" && sha256sum "$name" > "$name.sha256")
echo "Built $out/$name ($(du -h "$out/$name" | cut -f1))"
