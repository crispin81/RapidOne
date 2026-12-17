#!/usr/bin/env bash
# Builds seiza (Apache-2.0, github.com/theatrus/seiza), the stacking engine astro mode's Stack runs as a
# helper program, at the pinned commit, into src-tauri/binaries/ (git-ignored). RapidOne finds it there in
# development, or via SEIZA_BIN, or next to the RapidOne program in a release.
# With a target triple (scripts/build-seiza.sh x86_64-unknown-linux-gnu) it also writes
# src-tauri/binaries/seiza-<target>[.exe], the name tauri.release.conf.json's externalBin bundles (the
# installer puts it beside RapidOne as plain "seiza"). Release builds call it from prepare-release.sh
# (Mac, Windows) or inside build-linux-release.sh's container (Linux: Ubuntu 24.04's glibc, like the app).
set -euo pipefail
SEIZA_REV="b6dfb16a"   # pinned (astro plan: pin an exact version); bump deliberately
# On a bump: refresh licences/seiza/ (NOTICE.txt names this commit; recopy LICENSE, the Inter and
# constellation-lines licences, and check seiza still has no NOTICE file). Built unmodified: if we ever
# patch seiza, the changed files must say so (Apache-2.0 section 4b) and NOTICE.txt must list them.
target="${1:-}"
here="$(cd "$(dirname "$0")/.." && pwd)"
src="${SEIZA_SRC:-$here/../seiza-spike}"
if [ ! -d "$src/.git" ]; then git clone https://github.com/theatrus/seiza.git "$src"; fi
if ! git -C "$src" cat-file -e "$SEIZA_REV^{commit}" 2>/dev/null; then git -C "$src" fetch --quiet origin; fi
git -C "$src" checkout --quiet "$SEIZA_REV"
(cd "$src" && cargo build --release -p seiza-cli)
out="${CARGO_TARGET_DIR:-$src/target}/release"
exe=seiza; { [ "${OS:-}" = "Windows_NT" ] || [[ "$target" == *windows* ]]; } && exe=seiza.exe
mkdir -p "$here/src-tauri/binaries"
cp "$out/$exe" "$here/src-tauri/binaries/$exe"
echo "seiza $SEIZA_REV -> src-tauri/binaries/$exe"
if [ -n "$target" ]; then
  named="seiza-$target"; [[ "$exe" == *.exe ]] && named="$named.exe"
  cp "$out/$exe" "$here/src-tauri/binaries/$named"
  echo "seiza $SEIZA_REV -> src-tauri/binaries/$named (release externalBin)"
fi
