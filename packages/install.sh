#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copies the built desktop to its places:  bash packages/install.sh FOLDER [WHERE THE PROGRAMS ARE]
# FOLDER is the root of the system, such as "$pkgdir" when a package is made.
set -euo pipefail
to=${1:?Say where to install}
repo=$(cd "$(dirname "$0")/.." && pwd)
built=${2:-${CARGO_TARGET_DIR:-$repo/target}/release}
files=$repo/packages/files

for p in iterum-compositor iterum-shell iterum-settings iterum-lock iterum-terminal iterum-tasks iterum-files iterum-guide iterum-store iterum-install iterum-installer iterum-runtime iterum-kuroko iterum-ears iterum-voice iter iterumctl; do
  [ -e "$built/$p" ] || { echo "$p isn't built yet: $built/$p" >&2; exit 1; }
  install -Dm755 "$built/$p" "$to/usr/bin/$p"
done
# Made by kit/build.sh.
addons=${ITERUM_ADDONS:-$built/addons}
[ -d "$addons" ] || { echo "The add-ons aren't built yet: bash kit/build.sh $addons" >&2; exit 1; }
for a in "$addons"/*/; do
  install -Dm644 -t "$to/usr/share/iterum/addons/$(basename "$a")" "$a"addon.kdl "$a"addon.wasm
done
install -Dm755 -t "$to/usr/bin" "$files"/bin/*
install -Dm644 -t "$to/usr/share/applications" "$files"/applications/*.desktop
install -Dm644 -t "$to/usr/share/applications" "$files/applications/iterum-mimeapps.list"
# Tools that other packages bring, which nobody looks for in the Start menu.
install -Dm644 -t "$to/usr/share/iterum/overrides/applications" "$files"/overrides/*.desktop
install -Dm644 -t "$to/usr/share/libalpm/hooks" "$files"/hooks/*.hook
install -Dm644 -t "$to/usr/lib/systemd/system" "$files"/systemd/*
# How long switching off may take: for the services of the system, and for those of each user.
for who in system user; do install -Dm644 -t "$to/usr/lib/systemd/$who.conf.d" "$files/limits/iterum.conf"; done
# Avahi only looks for others, and tells nobody about this PC.
install -Dm644 -t "$to/usr/lib/systemd/system/avahi-daemon.service.d" "$files/avahi/iterum.conf"
install -Dm644 -t "$to/usr/lib/systemd/system/earlyoom.service.d" "$files/earlyoom/iterum.conf"
install -Dm644 -t "$to/usr/lib/systemd/system/plymouth-quit.service.d" "$files/plymouth/quit.conf"
install -Dm644 -t "$to/usr/lib/systemd/system/plymouth-quit-wait.service.d" "$files/plymouth/wait.conf"
install -Dm644 -t "$to/etc/systemd/system" "$files/login/systemd-user-sessions.service"
install -Dm644 "$files/flatpak/document-portal.conf" "$to/usr/lib/systemd/user/xdg-document-portal.service.d/iterum.conf"
# The Rust version of sudo answers to the usual names. The other one stays for packages that ask for it.
mkdir -p "$to/usr/local/bin"
for p in sudo sudoedit visudo; do ln -sfn "/usr/bin/$p-rs" "$to/usr/local/bin/$p"; done
# What AppArmor has to allow in addition to its own rules.
install -Dm644 -t "$to/etc/apparmor.d/local" "$files"/apparmor/*
install -Dm644 "$files/avahi/avahi-daemon.conf" "$to/usr/share/iterum/avahi-daemon.conf"
install -Dm644 "$files/avahi/avahi-share.conf" "$to/usr/share/iterum/avahi-share.conf"
install -Dm644 -t "$to/usr/lib/systemd/system-preset" "$files"/presets/*.preset
install -Dm644 -t "$to/usr/share/polkit-1/actions" "$files"/polkit/*.policy
install -Dm644 -t "$to/usr/share/dbus-1/services" "$files"/dbus/*.service
# Our icon theme, and its programs for desktops with another one.
mkdir -p "$to/usr/share/icons" && cp -r --no-preserve=mode,ownership "$repo"/brand/icons/* "$to/usr/share/icons/"
install -Dm644 -t "$to/usr/share/icons/hicolor/scalable/apps" "$repo"/brand/icons/Iterum/apps/scalable/org.iterum.*.svg "$files"/icons/*.svg
install -Dm644 -t "$to/usr/share/xdg-desktop-portal" "$files"/portal/*.conf
install -Dm644 "$files/flatpak/global" "$to/usr/share/iterum/flatpak/global"
install -Dm644 -t "$to/usr/lib/udev/rules.d" "$files"/udev/*.rules
install -Dm644 -t "$to/usr/lib/tmpfiles.d" "$files/flatpak/iterum-flatpak.conf" "$files/udev/iterum-usb.conf" "$files/pacman/iterum-pacman.conf"
for t in "$repo"/po/*.po; do
  folder=$to/usr/share/locale/$(basename "$t" .po)/LC_MESSAGES
  mkdir -p "$folder" && msgfmt -o "$folder/iterum.mo" "$t"
done
install -Dm644 "$files/shell/bashrc" "$to/usr/share/iterum/bashrc"
install -Dm644 -t "$to/etc/pam.d" "$files"/pam/*
install -Dm644 "$files/iterum.desktop" "$to/usr/share/wayland-sessions/iterum.desktop"
install -Dm644 -t "$to/usr/share/iterum/wallpapers" "$repo"/brand/wallpapers/*.jpg
# The typefaces of the designs. See brand/fonts/README.md.
install -Dm644 -t "$to/usr/share/fonts/iterum" "$repo"/brand/fonts/*.ttf
install -Dm644 -t "$to/usr/share/licenses/iterum" "$repo"/brand/fonts/OFL-*.txt
for theme in "$repo"/themes/*/; do
  install -Dm644 -t "$to/usr/share/iterum/themes/$(basename "$theme")" "$theme"*.kdl
done
install -Dm644 "$repo/LICENSE" "$to/usr/share/licenses/iterum/LICENSE"
# What "iter boot-animation" makes the user's own one from.
install -Dm644 -t "$to/usr/share/iterum/boot" "$repo/boot/iterum.script" "$repo/boot/iterum.plymouth" "$repo/boot/assets/wordmark.png"
python3 "$repo/boot/build.py" --out "$to/usr/share/plymouth/themes/iterum" > /dev/null
find "$to/usr/share/plymouth" -type f -exec chmod 644 {} +
