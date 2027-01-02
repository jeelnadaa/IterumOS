#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Everything that must pass before a commit. Stops at the first failure.
# Run on Linux:  bash tools/check.sh [--quick]     --quick leaves out the window tests
set -euo pipefail
cd "$(dirname "$0")/.."
step() { printf '\n== %s\n' "$1"; shift; "$@"; }
step "Documents" python3 tools/check_docs.py
step "Tools" python3 -m unittest discover tests
step "Texts to translate" python3 tools/texts.py --check
step "Numbers on the website" python3 tools/site_numbers.py --check
step "Formatting" cargo fmt --all --check
step "Lints" cargo clippy -q --workspace --all-targets --locked -- -D warnings
step "Tests" cargo test -q --workspace --locked
step "The kit for add-ons" cargo test -q --manifest-path kit/Cargo.toml --workspace --locked
if [ "${1:-}" != --quick ]; then
  step "Build" cargo build -q --workspace --locked
  export ITERUM_ADDONS=${CARGO_TARGET_DIR:-$PWD/target}/addons
  step "Add-ons" bash kit/build.sh "$ITERUM_ADDONS"
  step "Windows, with keys and mouse" python3 tests/desktop/test_windows.py
  step "The parts around the windows" python3 tests/desktop/test_shell.py
  step "Everyday habits in each design" python3 tests/desktop/test_habits.py
  step "The three designs" python3 tests/desktop/test_designs.py
  step "Other programs in the design" python3 tests/desktop/test_others.py
  step "Kuroko, the assistant" python3 tests/desktop/test_kuroko.py
  step "Two hundred sentences by voice" python3 tests/system/test_hearing.py "${CARGO_TARGET_DIR:-target}/debug"
  step "Natural voices" python3 tests/system/test_speaking.py "${CARGO_TARGET_DIR:-target}/debug"
  step "The programs" python3 tests/desktop/test_apps.py
  step "Speakers and microphones" python3 tests/system/test_sound.py "${CARGO_TARGET_DIR:-target}/debug"
  step "The package" python3 tests/system/test_package.py "${CARGO_TARGET_DIR:-target}/debug"
  step "Whether a start was good" python3 tests/system/test_started_well.py
  step "Shared folders" python3 tests/system/test_share.py "${CARGO_TARGET_DIR:-target}/debug"
  step "The firewall" python3 tests/system/test_firewall.py "${CARGO_TARGET_DIR:-target}/debug"
  step "Pictures of the approved designs" python3 tests/desktop/test_pictures.py
  step "Settings as a screen reader uses it" python3 tests/ui/test_settings.py "${CARGO_TARGET_DIR:-target}/debug"
fi
printf '\nAll checks passed.\n'
