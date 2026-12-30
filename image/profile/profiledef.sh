#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# shellcheck disable=SC2034
# Read by mkarchiso. See https://gitlab.archlinux.org/archlinux/archiso
iso_name="iterumos"
iso_label="ITERUMOS"
iso_publisher="IterumOS <https://github.com/jeelnadaa/IterumOS>"
iso_application="IterumOS live system"
iso_version="$(date --utc --date="@${SOURCE_DATE_EPOCH:-$(date +%s)}" +%Y.%m.%d)"
install_dir="iterum"
buildmodes=('iso')
bootmodes=('bios.syslinux' 'uefi.systemd-boot')
pacman_conf="pacman.conf"
airootfs_image_type="squashfs"
# zstd starts programs much faster than xz and is only a little larger.
airootfs_image_tool_options=('-comp' 'zstd' '-Xcompression-level' "${ITERUM_ZSTD_LEVEL:-15}" '-b' '256K')
file_permissions=(
  ["/etc/shadow"]="0:0:400"
  ["/etc/gshadow"]="0:0:400"
  ["/etc/sudoers.d"]="0:0:750"
  ["/etc/sudoers.d/live"]="0:0:440"
  ["/home/live"]="1000:1000:700"
)
