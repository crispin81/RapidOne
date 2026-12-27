#!/usr/bin/env bash
# cpucheck.dll: the processor check setup.exe runs (src-tauri/installer/cpucheck.rs), into src-tauri/windows-legacy/.
# 32-bit, as NSIS's installers are. Needs that Rust target once: rustup target add i686-pc-windows-msvc
# Usage: scripts/build-cpucheck.sh [i686 Windows target]
set -euo pipefail
cd "$(dirname "$0")/.."
target="${1:-i686-pc-windows-msvc}"
mkdir -p src-tauri/windows-legacy
rustc --edition 2021 --crate-type cdylib --crate-name cpucheck --target "$target" \
  -C opt-level=s -C strip=symbols -C target-feature=+crt-static --remap-path-prefix "$PWD=." \
  -o src-tauri/windows-legacy/cpucheck.dll src-tauri/installer/cpucheck.rs
ls -l src-tauri/windows-legacy/cpucheck.dll
