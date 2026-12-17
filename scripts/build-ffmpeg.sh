#!/usr/bin/env bash
# Builds the small ffmpeg that astro Edit's 3D Fly-through bundles (Chris, 13 Dec 2026: "bundle ffmpeg in
# installers"): only what the fly-through uses (raw RGB frames in through a pipe, H.264 by x264, MP4 out,
# and the concat demuxer that joins the parts), nothing else. Written to
# src-tauri/binaries/rapidone-ffmpeg-<target>[.exe], which tauri.release.conf.json bundles (externalBin) beside
# RapidOne as `rapidone-ffmpeg`, a name of its own so it never clashes with a system ffmpeg (the .deb puts
# it in /usr/bin).
#
# Sources: Ubuntu's copies of the FFmpeg 8.0.1 release and x264 (git 0480cb0, 10 Sep 2025), pinned by
# SHA-256. GPL: FFmpeg with x264 is GPL-2.0-or-later. licences/ffmpeg/ carries the licence texts and where
# the source is; the release workflow also attaches these two source tarballs to each release.
#
# Usage: scripts/build-ffmpeg.sh [rust target triple] (default: this machine's).
# Linux and Mac: a C compiler, make, nasm, pkg-config, curl, xz. Windows: an MSYS2 MINGW64 shell with
# mingw-w64-x86_64-gcc, mingw-w64-x86_64-pkgconf, make, nasm, diffutils.
# Linux releases build it inside build-linux-release.sh's Ubuntu 24.04 container (the host's glibc may be newer).
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
target="${1:-$(rustc -vV | sed -n 's/^host: //p')}"

FFMPEG_URL="https://archive.ubuntu.com/ubuntu/pool/universe/f/ffmpeg/ffmpeg_8.0.1.orig.tar.xz"
FFMPEG_SHA="05ee0b03119b45c0bdb4df654b96802e909e0a752f72e4fe3794f487229e5a41"
X264_URL="https://archive.ubuntu.com/ubuntu/pool/universe/x/x264/x264_0.165.3223+git20250910.0480cb0.orig.tar.xz"
X264_SHA="de68ca43d0c6e09baeb86a38ed5cde86b0a84a21d6babcc569804201dc9df133"

work="$here/src-tauri/ffmpeg-build"
exe=""
case "$target" in *windows*) exe=".exe" ;; esac
out="$here/src-tauri/binaries/rapidone-ffmpeg-$target$exe"
stamp="$work/built-$target"
# Already built from these same sources: nothing to do.
if [ -f "$out" ] && [ "$(cat "$stamp" 2>/dev/null)" = "$FFMPEG_SHA $X264_SHA" ]; then
  echo "rapidone-ffmpeg for $target is already built ($out)."
  exit 0
fi
mkdir -p "$work"
cd "$work"

fetch() { # url sha
  local f="${1##*/}"
  if [ ! -f "$f" ]; then curl -fsSL -o "$f.part" "$1" && mv "$f.part" "$f"; fi
  local got
  got="$( (sha256sum "$f" 2>/dev/null || shasum -a 256 "$f") | cut -d' ' -f1)"
  [ "$got" = "$2" ] || { echo "$f: SHA-256 $got, expected $2" >&2; rm -f "$f"; exit 1; }
}
fetch "$FFMPEG_URL" "$FFMPEG_SHA"
fetch "$X264_URL" "$X264_SHA"

rm -rf src prefix && mkdir -p src prefix
prefix="$work/prefix"
tar -xJf "${X264_URL##*/}" -C src
tar -xJf "${FFMPEG_URL##*/}" -C src
jobs="$(nproc 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || echo 4)"

ldflags="-L$prefix/lib"
case "$target" in
  *windows*) ldflags="$ldflags -static" ;;
  *linux*) ldflags="$ldflags -static-libgcc" ;;
esac

# x264: the library only, static.
(cd src/x264-* && ./configure --prefix="$prefix" --enable-static --enable-pic --disable-cli --disable-opencl \
  --disable-avs --disable-swscale --disable-lavf --disable-ffms --disable-gpac --disable-lsmash && make -j"$jobs" && make install)

# FFmpeg: everything off, then only what the fly-through uses.
(cd src/ffmpeg-* && PKG_CONFIG_PATH="$prefix/lib/pkgconfig" ./configure --prefix="$prefix" \
  --pkg-config-flags=--static --extra-cflags="-I$prefix/include" --extra-ldflags="$ldflags" \
  --enable-gpl --enable-libx264 --disable-autodetect --disable-everything --disable-doc --disable-debug \
  --disable-network --disable-ffplay --disable-ffprobe --enable-ffmpeg \
  --enable-protocol=file,pipe,fd --enable-demuxer=rawvideo,concat,mov --enable-muxer=mp4 \
  --enable-encoder=libx264 --enable-decoder=rawvideo --enable-parser=h264 --enable-bsf=h264_mp4toannexb \
  --enable-filter=scale,format,null --enable-swscale \
  && make -j"$jobs" && make install)

mkdir -p "$here/src-tauri/binaries"
cp "$prefix/bin/ffmpeg$exe" "$out"
strip "$out" 2>/dev/null || true
echo "$FFMPEG_SHA $X264_SHA" > "$stamp"
rm -rf src prefix
echo "Built $out ($(du -h "$out" | cut -f1))"
"$out" -hide_banner -version | head -1
