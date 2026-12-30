#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Prepares an Arch Linux system (WSL2 or a container) to build and test IterumOS.
# Run as root:  bash tools/setup-dev.sh
#
# Packages come from the dated snapshot in image/snapshot, the same one the ISO
# is built from. Without that, a program could be built against newer libraries
# than the ones it runs with.
set -euo pipefail
cd "$(dirname "$0")/.."

[ "$(id -u)" = 0 ] || { echo "Run this as root." >&2; exit 1; }
[ -f /etc/arch-release ] || { echo "This needs Arch Linux." >&2; exit 1; }

snapshot=$(tr -d '[:space:]' < image/snapshot)
mirrors=/etc/pacman.d/mirrorlist
line="Server = https://archive.archlinux.org/repos/$snapshot/\$repo/os/\$arch"
if ! grep -qxF "$line" "$mirrors"; then
  [ -e "$mirrors.before-iterum" ] || cp "$mirrors" "$mirrors.before-iterum"
  printf '# Pinned for IterumOS. The original is %s.before-iterum\n%s\n' "$mirrors" "$line" > "$mirrors"
fi
sed -i 's/^#\?ParallelDownloads.*/ParallelDownloads = 10/' /etc/pacman.conf

# The package list comes from the archive, so versions are fixed. The files come
# from the fast mirror when it still has them. pacman checks every signature.
pacman -Syy
fast=$(mktemp)
trap 'rm -f "$fast" "$fast.mirrors"' EXIT
{ echo 'Server = https://fastly.mirror.pkgbuild.com/$repo/os/$arch'; echo "$line"; } > "$fast.mirrors"
sed "s#^Include = $mirrors#Include = $fast.mirrors#" /etc/pacman.conf > "$fast"

# -uu also moves packages back if this system is newer than the snapshot.
pacman --config "$fast" -Suu --noconfirm --needed \
  base-devel git rsync python python-pillow python-gobject python-dbus jq \
  rust clang mold pkgconf \
  gtk4 gtk4-layer-shell vte4 libadwaita \
  libinput seatd libxkbcommon libdisplay-info mesa wayland-protocols pixman systemd-libs \
  xorg-server-xvfb xorg-xwayland xdotool xorg-xeyes weston foot wtype grim wl-clipboard \
  at-spi2-core dbus ttf-dejavu inter-font \
  archiso squashfs-tools qemu-system-x86 qemu-img qemu-hw-display-virtio-gpu \
  qemu-hw-display-virtio-vga qemu-hw-display-qxl edk2-ovmf socat ffmpeg
echo "Ready. Snapshot: $snapshot"
