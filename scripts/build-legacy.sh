#!/usr/bin/env bash
# RapidOne Legacy for Windows: the same app with an ONNX Runtime that runs without AVX2, for setup.exe to install
# on older processors (src-tauri/installer/legacy.nsh). Run in Git Bash. Into src-tauri/windows-legacy/.
# prepare-release.sh runs it for every Windows release.
#
# Usage: scripts/build-legacy.sh <folder with onnxruntime.lib> [more options for tauri build]
#
# The folder comes from pykeio/ort-artifacts at c6d58d1 (Apache-2.0; what `ort` itself downloads is built with it):
#   deno run -A src/build.ts -v 1.31.0 -s --directml
# with scripts/legacy-onnx-no-avx2.patch. ONNX Runtime still picks its AVX2
# and AVX-512 maths by itself where the processor has them. Keep the version the one `ort` pins (ONNX Runtime 1.31).
#
# It has its own Cargo target folder, so the standard build is never touched.
set -euo pipefail
cd "$(dirname "$0")/.."
lib="${1:?folder with onnxruntime.lib}"
shift
[ -f "$lib/onnxruntime.lib" ] || { echo "$lib/onnxruntime.lib is missing" >&2; exit 1; }
lib="$(cygpath -m "$(cd "$lib" && pwd)")"

export ORT_LIB_PATH="$lib"
export CARGO_TARGET_DIR="$PWD/src-tauri/target-legacy"
export VITE_RAPIDONE_LEGACY=1
# With a library of our own, `ort` leaves DirectML's Windows libraries to us (all in the Windows SDK).
export RUSTFLAGS="${RUSTFLAGS:-} -L native=$lib -C link-arg=dxguid.lib -C link-arg=dxcore.lib -C link-arg=dxgi.lib -C link-arg=d3d12.lib -C link-arg=DirectML.lib"
npx tauri build --no-bundle --features legacy --config src-tauri/tauri.legacy.conf.json "$@"

mkdir -p src-tauri/windows-legacy
cp "$CARGO_TARGET_DIR/release/RapidOne.exe" src-tauri/windows-legacy/RapidOne-Legacy.exe
ls -l src-tauri/windows-legacy
