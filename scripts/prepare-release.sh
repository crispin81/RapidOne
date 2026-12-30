#!/usr/bin/env bash
# Stage what a release build bundles beyond the code (src-tauri/tauri.release.conf.json):
# uv and RapidRetouch's engine source, both from the RapidRetouch module commit
# Cargo.lock pins, and a check that the AI models are all in models/.
# Usage: scripts/prepare-release.sh [rust target triple] (default: this machine's).
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
cd "$here"

if [ -f src-tauri/.cargo/config.toml ]; then
  echo "The modules are linked to local clones: run 'npm run unlink-modules' first." >&2
  exit 1
fi

target="${1:-$(rustc -vV | sed -n 's/^host: //p')}"

# Every model the installer carries (never autostyle-*.json: trained styles are personal).
missing=0
for f in birefnet-lite.onnx denoise-student.onnx depth-anything-v2-small.onnx moge-2-vits-normal.onnx moge-2-vitb-normal.onnx \
         grounding-dino-tiny-int8.onnx grounding-dino-tokenizer.json lama_fp32.onnx mobile_sam_image_encoder.onnx \
         sam_mask_decoder_multi.onnx selfie-multiclass-256.onnx realplksr-x2.onnx MODELS-LICENCES.txt NOTICE-DINOv2.txt; do
  [ -f "models/$f" ] || { echo "missing models/$f (npm run fetch-models)" >&2; missing=1; }
done
[ "$missing" = 0 ] || exit 1

# The RapidRetouch module as Cargo checked it out (the pinned commit).
plugin_manifest="$(cd src-tauri && cargo metadata --format-version 1 --locked 2>/dev/null \
  | node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>{const p=JSON.parse(s).packages.find(p=>p.name==="tauri-plugin-rapidretouch");console.log(p.manifest_path)})')"
module="$(dirname "$(dirname "$plugin_manifest")")"
[ -f "$module/engine/pyproject.toml" ] || { echo "RapidRetouch engine not found at $module/engine" >&2; exit 1; }

rm -rf src-tauri/retouch-engine
mkdir -p src-tauri/retouch-engine
cp "$module/engine/pyproject.toml" "$module/engine/uv.lock" "$module/engine/README.md" src-tauri/retouch-engine/
cp -r "$module/engine/src" src-tauri/retouch-engine/src
find src-tauri/retouch-engine -name __pycache__ -type d -prune -exec rm -rf {} +

# The module's own uv fetcher (pinned version), run from a scratch copy so it
# writes there rather than into Cargo's checkout.
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/scripts"
cp "$module/scripts/fetch-uv.sh" "$tmp/scripts/"
bash "$tmp/scripts/fetch-uv.sh" "$target"
mkdir -p src-tauri/binaries
cp "$tmp"/src-tauri/binaries/uv-"$target"* src-tauri/binaries/

# The fly-through's ffmpeg (tauri.release.conf.json externalBin, scripts/build-ffmpeg.sh). Linux builds it inside
# build-linux-release.sh's container (this machine's glibc may be newer than Ubuntu 24.04's); Windows in an MSYS2
# shell first (the release workflow's step, or by hand); a Mac here.
ff="src-tauri/binaries/rapidone-ffmpeg-$target"
[[ "$target" == *windows* ]] && ff="$ff.exe"
if [[ "$target" == *apple-darwin ]]; then
  scripts/build-ffmpeg.sh "$target"
elif [[ "$target" == *windows* ]] && [ ! -f "$ff" ]; then
  echo "$ff missing: run scripts/build-ffmpeg.sh $target in an MSYS2 MINGW64 shell first." >&2
  exit 1
fi

# Astro Stack's engine, seiza (Apache-2.0, unmodified, pinned in build-seiza.sh; its licences are in
# licences/seiza/): bundled beside RapidOne through externalBin. Linux builds it inside
# build-linux-release.sh's container (glibc, as ffmpeg); Mac and Windows here.
if [[ "$target" != *linux* ]]; then
  scripts/build-seiza.sh "$target"
fi

# Windows: Microsoft's C++ runtime beside RapidOne.exe (tauri.release.windows.conf.json). ONNX Runtime,
# built into the exe, needs msvcp140*.dll / vcruntime140*.dll, which aren't part of Windows: a PC without
# the Visual C++ Redistributable couldn't start RapidOne. Microsoft allows shipping them with an app
# ("app-local"); taken from Visual Studio's own redistributable folder.
if [[ "$target" == *windows-msvc ]]; then
  crt="$(ls -d "/c/Program Files (x86)/Microsoft Visual Studio/"*/*/VC/Redist/MSVC/*/x64/Microsoft.VC14*.CRT          "/c/Program Files/Microsoft Visual Studio/"*/*/VC/Redist/MSVC/*/x64/Microsoft.VC14*.CRT 2>/dev/null | sort | tail -1 || true)"
  [ -n "$crt" ] || { echo "Visual Studio's C++ redistributable folder not found (VC/Redist/MSVC/*/x64/Microsoft.VC14*.CRT)" >&2; exit 1; }
  rm -rf src-tauri/windows-lib
  mkdir -p src-tauri/windows-lib
  for f in msvcp140.dll msvcp140_1.dll vcruntime140.dll vcruntime140_1.dll; do cp "$crt/$f" src-tauri/windows-lib/; done
  echo "C++ runtime from $crt"
  # DirectML.dll beside RapidOne.exe too, in both installers: ONNX Runtime needs DirectML 1.8 or newer, and the
  # copy in Windows 10 and Windows 11 before 22H2 is older, so AI Noise would fall back to the CPU. ort downloads
  # it into its cache with the ONNX Runtime it builds in.
  ort_cache="$(cygpath -u "${LOCALAPPDATA:-$USERPROFILE/AppData/Local}")/ort.pyke.io/dfbin/$target"
  dml="$(ls -t "$ort_cache"/*/DirectML.dll 2>/dev/null | head -1 || true)"
  [ -n "$dml" ] || { echo "DirectML.dll not found in ort's cache ($ort_cache): run a cargo build first" >&2; exit 1; }
  cp "$dml" src-tauri/windows-lib/
  echo "DirectML from $dml"
  # Microsoft's newer shader compiler (DXC) beside RapidOne.exe, in both installers: wgpu loads dxcompiler.dll from
  # there by itself when RapidOne renders with DirectX 12. Without it wgpu uses Windows' old FXC, which refuses the
  # tone shader, so DirectX 12 never rendered (up to 1.4.1). From the Windows SDK's Redist folder, whose files
  # Microsoft lets apps ship unmodified (src-tauri/installer/dxc-licence/NOTICE.txt).
  # wgpu 30 needs DXC 1.8.2502 or newer; a newer SDK's copy is only ever newer.
  dxc="/c/Program Files (x86)/Windows Kits/10/Redist/D3D/x64/dxcompiler.dll"
  [ -f "$dxc" ] || { echo "$dxc not found: install the Windows 11 SDK (10.0.26100 or newer)" >&2; exit 1; }
  dxc_version="$(powershell.exe -NoProfile -Command "(Get-Item '$(cygpath -w "$dxc")').VersionInfo.FileVersion" | tr -d '\r')"
  [ "$(printf '%s\n' 1.8.2502 "$dxc_version" | sort -V | head -1)" = 1.8.2502 ] || { echo "dxcompiler.dll is $dxc_version: RapidOne needs 1.8.2502 or newer (update the Windows SDK)" >&2; exit 1; }
  cp "$dxc" src-tauri/windows-lib/
  echo "DXC $dxc_version from $dxc"
  # RapidOne Legacy and the processor check, which setup.exe carries (src-tauri/installer/legacy.nsh). Built before
  # the standard app, from the same code: both go through dist/, and the standard build must be the last to write it.
  [ -n "${RAPIDONE_LEGACY_ORT:-}" ] || { echo "Set RAPIDONE_LEGACY_ORT to the folder with RapidOne Legacy's onnxruntime.lib (scripts/build-legacy.sh says how it's made)" >&2; exit 1; }
  rm -rf src-tauri/windows-legacy
  scripts/build-cpucheck.sh
  scripts/build-legacy.sh "$RAPIDONE_LEGACY_ORT"
fi

# Apple Silicon: ONNX Runtime's WebGPU library (libwebgpu_dawn.dylib; depth, Creative and GPU (Smarter) run
# on WebGPU there) goes in the app's Contents/Frameworks (tauri.release.conf.json, macOS.frameworks), where
# the program looks for it (build.rs rpath). Without it the app doesn't start. ort keeps it in its cache
# beside the ONNX Runtime it links in.
if [[ "$target" == aarch64-apple-darwin ]]; then
  dawn="$(ls -t "$HOME/Library/Caches/ort.pyke.io/dfbin/$target"/*/libwebgpu_dawn.dylib 2>/dev/null | head -1 || true)"
  [ -n "$dawn" ] || { echo "libwebgpu_dawn.dylib not found in ort's cache: run a cargo build first" >&2; exit 1; }
  rm -rf src-tauri/mac-lib
  mkdir -p src-tauri/mac-lib
  cp "$dawn" src-tauri/mac-lib/
  echo "WebGPU (Dawn) from $dawn"
fi

echo "Release files staged for $target (RapidRetouch engine from $module)."
