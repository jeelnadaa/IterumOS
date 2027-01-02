#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Prepares an Arch Linux system (WSL2 or a container) to build and test IterumOS.
# Run as root:  bash tools/setup-dev.sh [--build-only]
# --build-only leaves out virtual machines and the ISO tools.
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
  {
    echo "# Pinned for IterumOS. The original is $mirrors.before-iterum"
    echo "# Versions come from the archive. CacheServer is a faster source of the same signed files."
    echo 'CacheServer = https://fastly.mirror.pkgbuild.com/$repo/os/$arch'
    echo "$line"
  } > "$mirrors"
fi
sed -i 's/^#\?ParallelDownloads.*/ParallelDownloads = 10/' /etc/pacman.conf

# Slim containers leave out the files of all languages. Our tests check that they are real.
if [ ! -e /usr/share/i18n/locales/ar_EG ]; then
  sed -i '/^NoExtract/d' /etc/pacman.conf
  again=(glibc tzdata xkeyboard-config)
fi

# -uu also moves packages back if this system is newer than the snapshot.
build=(
  base-devel git rsync procps-ng libnotify python python-pillow python-gobject python-dbus jq
  rust rust-wasm clang mold pkgconf
  gtk4 gtk4-layer-shell vte4 libadwaita
  libinput seatd libxkbcommon libdisplay-info mesa wayland-protocols pixman systemd-libs
  xorg-server-xvfb xorg-xwayland xdotool xorg-xeyes weston foot wtype grim wl-clipboard pipewire pipewire-audio pipewire-pulse wireplumber
  at-spi2-core bubblewrap nftables iproute2 cups ghostscript wf-recorder dnsmasq wayvnc samba smbclient fcitx5 fcitx5-hangul wayland-utils ffmpeg restic dbus ttf-dejavu inter-font papirus-icon-theme firefox xwayland-satellite
  adw-gtk-theme qt6ct qt6-wayland kvantum dconf gvfs gnome-keyring gtk3-demos gtk4-demos libadwaita-demos
)
machines=(
  archiso squashfs-tools qemu-system-x86 qemu-img qemu-hw-display-virtio-gpu
  qemu-hw-display-virtio-vga qemu-hw-display-qxl edk2-ovmf socat ffmpeg
)
[ "${1:-}" = --build-only ] && machines=()
install=(pacman -Syyuu --noconfirm --needed "${build[@]}" "${machines[@]}")
# The fast mirror drops old versions. If one is missing, take all from the archive.
# The archive is one server for everybody and sometimes stands still for minutes. What arrived is kept, so each
# try goes on where the last one stopped. Nothing is installed before every file is there and its signature is right.
# A file that arrived damaged is taken away first, or every further try would find it again. Its signature is what tells.
try() {
  local said damaged
  said=$(mktemp)
  LC_ALL=C "$@" 2>&1 | tee "$said"
  local code=${PIPESTATUS[0]}
  for damaged in $(sed -n 's/^error: \([^ :]*\): signature from .* is invalid$/\1/p' "$said" | sort -u); do
    echo "$damaged arrived damaged and is fetched again." >&2
    rm -f /var/cache/pacman/pkg/"$damaged"-[0-9]*
  done
  rm -f "$said"
  return "$code"
}
patiently() {
  try "$@" && return
  sed -i '/^CacheServer/d' "$mirrors"
  for wait in 20 60 120 0; do
    try "$@" --disable-download-timeout && return
    [ "$wait" -gt 0 ] || exit 1
    echo "The package server didn't answer. Another try in $wait seconds." >&2
    sleep "$wait"
  done
}
patiently "${install[@]}"
[ -z "${again:-}" ] || patiently pacman -S --noconfirm "${again[@]}"

echo "Ready. Snapshot: $snapshot"
