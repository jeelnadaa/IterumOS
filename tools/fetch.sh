# SPDX-License-Identifier: GPL-3.0-or-later
# For scripts that install packages of Arch. Read with ".", and then:  try pacman …
# A package can be rebuilt under the same version. The archive keeps the first one it got, while its list describes the
# new one, so what it hands out never fits. Then the other source has the right one. pacman checks the signature of that, too.
# The same helps with a file that arrived damaged, which every further try would find again.
fast=https://fastly.mirror.pkgbuild.com
try() {
  local said file repo
  said=$(mktemp)
  LC_ALL=C "$@" 2>&1 | tee "$said"
  local code=${PIPESTATUS[0]}
  for file in $(sed -n 's/^.*:: File \([^ ]*\) is corrupted.*$/\1/p' "$said" | sort -u); do
    echo "$(basename "$file") doesn't fit its signature. It is fetched from the other source." >&2
    rm -f "$file" "$file.sig"
    for repo in core extra; do
      curl -fsSL -m 120 -o "$file" "$fast/$repo/os/x86_64/$(basename "$file")" && break
    done
  done
  rm -f "$said"
  return "$code"
}
