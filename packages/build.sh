#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Builds the desktop and puts it in a small package repository for the ISO.
# Run as root on Arch Linux:  bash packages/build.sh [REPOSITORY FOLDER]
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
out=${1:-/var/cache/iterum/repo}
target=${CARGO_TARGET_DIR:-$repo/target}

cargo build --release --locked --workspace --manifest-path "$repo/Cargo.toml"

export ITERUM_REPO=$repo ITERUM_BUILT=$target/release
# The number of commits only grows, so a newer build always counts as an update.
git="git -c safe.directory=* -C $repo"
ITERUM_VERSION=0.1.0.r$($git rev-list --count HEAD).g$($git rev-parse --short HEAD)
export ITERUM_VERSION

# makepkg refuses to run as root, so it gets a folder and a user of its own.
work=$(mktemp -d /var/tmp/iterum-package.XXXXXX)
trap 'rm -rf --one-file-system "$work"' EXIT
cp "$repo/packages/iterum/PKGBUILD" "$work/"
mkdir "$work/out" "$work/bin"
find "$ITERUM_BUILT" -maxdepth 1 -type f -executable \( -name "iterum*" -o -name iter \) -exec cp -t "$work/bin" {} +
bash "$repo/kit/build.sh" "$work/bin/addons"
export ITERUM_BUILT=$work/bin
chown -R nobody: "$work"
(cd "$work" && runuser -u nobody -- env HOME="$work" ITERUM_REPO="$ITERUM_REPO" ITERUM_BUILT="$ITERUM_BUILT" ITERUM_VERSION="$ITERUM_VERSION" \
  PKGDEST="$work/out" BUILDDIR="$work/build" PKGEXT=.pkg.tar.zst makepkg --nodeps --force --noconfirm)

mkdir -p "$out"
rm -f "$out"/iterum-*.pkg.tar.zst "$out"/iterum.db* "$out"/iterum.files*
mv "$work"/out/*.pkg.tar.zst "$out/"
repo-add -q "$out/iterum.db.tar.gz" "$out"/*.pkg.tar.zst
echo "Built iterum $ITERUM_VERSION in $out"
