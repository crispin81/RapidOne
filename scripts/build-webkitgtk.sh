#!/usr/bin/env bash
# Compiles WebKitGTK (LGPL-2.1+/BSD), the engine that draws RapidOne's window on Linux, for the AppImage.
# Ubuntu 24.04's own package stays a series behind; this is upstream's release, unmodified, built ON
# Ubuntu 24.04 so it needs no newer system than the rest of the AppImage (glibc 2.39). The .deb doesn't
# use it: it runs on the system's own WebKit.
# Upstream has no NVIDIA block: that (and WEBKIT_FORCE_DMABUF_RENDERER) is a patch in Debian's and
# Ubuntu's packages. main.rs still sets the variable for the .deb; here it does nothing.
#
# Runs as root in a clean ubuntu:24.04 container (.github/workflows/webkit.yml does). Takes hours, so it's
# done once per version and the result is kept; build-linux-release.sh takes it through RAPIDONE_WEBKIT.
# Stops and leaves with 75 after BUILD_MINUTES (if set): run it again and ccache carries on from there.
# Usage: scripts/build-webkitgtk.sh <output folder>
#   -> webkitgtk-<version>-ubuntu24.04-x86_64.tar.gz (the libraries) and upstream's source tarball,
#      which has to be offered beside any AppImage that carries it (LGPL).
# A new version: change these two (the SHA-256 is in webkitgtk.org/releases/webkitgtk-<version>.tar.xz.sums)
# and the version in licences/webkitgtk/NOTICE.txt.
set -euo pipefail
WEBKIT_VERSION=2.54.5
WEBKIT_SHA256=006a84c92c71a7f168d4dce7db8b3cbe7bd92fe6cb5c87565cdbfd56aedbd7b1

if [ "${1:-}" = --version ]; then echo "$WEBKIT_VERSION"; exit; fi
. /etc/os-release
[ "$VERSION_ID" = 24.04 ] || { echo "Build this on Ubuntu 24.04 (glibc), not $PRETTY_NAME" >&2; exit 1; }
mkdir -p "$1"; out="$(realpath "$1")"
work="${WEBKIT_WORK:-/tmp/webkit}"
tarball="webkitgtk-$WEBKIT_VERSION.tar.xz"
multi=x86_64-linux-gnu

export DEBIAN_FRONTEND=noninteractive
sed -i 's/^Types: deb$/Types: deb deb-src/' /etc/apt/sources.list.d/ubuntu.sources
apt-get update -q
apt-get build-dep -y -q --no-install-recommends webkit2gtk
apt-get install -y -q --no-install-recommends clang ninja-build ccache curl ca-certificates xz-utils python3 file binutils

mkdir -p "$work"; cd "$work"
[ ! -e src ] && [ ! -e stage ] || { echo "$work has an earlier build: start from an empty folder" >&2; exit 1; }
[ -f "$tarball" ] || curl -fsSL --retry 3 -o "$tarball" "https://webkitgtk.org/releases/$tarball"
echo "$WEBKIT_SHA256  $tarball" | sha256sum -c
mkdir src; tar xf "$tarball" -C src --strip-components=1

# As Ubuntu builds its own (clang, which Skia asks for; the same optional parts left out).
export CCACHE_DIR="${CCACHE_DIR:-$work/ccache}" CCACHE_MAXSIZE=5G
# The next two let ccache keep files that use a precompiled header, which is most of them.
export CCACHE_SLOPPINESS=pch_defines,time_macros,include_file_mtime,include_file_ctime
export CXXFLAGS="-Xclang -fno-pch-timestamp"
export LDFLAGS="-Wl,--build-id -Wl,-z,relro -Wl,-z,now"
cmake -S src -B build -GNinja -DPORT=GTK -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_C_COMPILER=clang -DCMAKE_CXX_COMPILER=clang++ \
  -DCMAKE_INSTALL_PREFIX=/usr -DCMAKE_INSTALL_LIBDIR="lib/$multi" -DCMAKE_INSTALL_LIBEXECDIR="lib/$multi" \
  -DCMAKE_BUILD_WITH_INSTALL_RPATH=ON -DUSE_GTK4=OFF \
  -DENABLE_DOCUMENTATION=OFF -DENABLE_INTROSPECTION=OFF -DENABLE_MINIBROWSER=OFF -DENABLE_WEBDRIVER=OFF \
  -DENABLE_SPEECH_SYNTHESIS=OFF -DUSE_AVIF=OFF -DUSE_JPEGXL=OFF -DUSE_LIBBACKTRACE=OFF
# WebKit's generated headers first: its network process includes WebKitDirectoryInputStreamData.h without
# saying it depends on it, so with few processors the header could be missing (22 Dec, at 8825 of 8937).
# The .c files too: the Wayland pointer headers are only made beside those, by the same rule.
# -k 0: one failure doesn't stop the rest, so a run shows every fault and ccache keeps all it can. Run a
# second time if it failed: a file that only came too early for another such header compiles then.
ninja -C build -t targets rule CUSTOM_COMMAND | grep -E '(WebKitGTK/DerivedSources|DerivedSources/WebKit)/.*\.[ch]$' | sort -u > headers.txt
grep -q WebKitDirectoryInputStreamData.h headers.txt
grep -q relative-pointer-unstable-v1-protocol.c headers.txt
code=0
timeout "${BUILD_MINUTES:-0}m" bash -c \
  'xargs ninja -C build -j "$(nproc)" < headers.txt && { ninja -C build -j "$(nproc)" -k 0 || ninja -C build -k 0; }' || code=$?
ccache -s || true
if [ "$code" = 124 ]; then echo "Out of time: run again to carry on."; exit 75; fi
[ "$code" = 0 ] || exit "$code"

# Only what runs: no headers, no link names (the app is built against Ubuntu's own).
DESTDIR="$work/installed" cmake --install build --strip >/dev/null
from="installed/usr/lib/$multi"; lib="stage/usr/lib/$multi"
mkdir -p "$lib/webkit2gtk-4.1/injected-bundle"
cp -a "$from"/libwebkit2gtk-4.1.so.0* "$from"/libjavascriptcoregtk-4.1.so.0* "$lib/"
cp "$from"/webkit2gtk-4.1/WebKit*Process "$lib/webkit2gtk-4.1/"
cp "$from"/webkit2gtk-4.1/injected-bundle/libwebkit2gtkinjectedbundle.so "$lib/webkit2gtk-4.1/injected-bundle/"

# It must be the version asked for, load on plain 24.04, and need nothing newer than the app does.
python3 - "$WEBKIT_VERSION" "$work/$lib" <<'PY'
import ctypes, sys
want, lib = sys.argv[1:]
ctypes.CDLL(f"{lib}/libjavascriptcoregtk-4.1.so.0", ctypes.RTLD_GLOBAL)
w = ctypes.CDLL(f"{lib}/libwebkit2gtk-4.1.so.0")
got = ".".join(str(getattr(w, f"webkit_get_{p}_version")()) for p in ("major", "minor", "micro"))
print("WebKitGTK", got)
sys.exit(got != want)
PY
newest="$(find "$lib" -type f -exec sh -c 'objdump -T "$1" 2>/dev/null' _ {} \; | grep -oE 'GLIBC_2\.[0-9]+' | sort -Vu | tail -1)"
echo "Needs up to $newest"
[ "$(printf '%s\nGLIBC_2.39\n' "$newest" | sort -V | tail -1)" = GLIBC_2.39 ] || { echo "Needs a newer glibc than 24.04's" >&2; exit 1; }

tar czf "$out/webkitgtk-$WEBKIT_VERSION-ubuntu24.04-x86_64.tar.gz" --owner=0 --group=0 -C stage usr/lib
cp "$tarball" "$out/"
ls -lh "$out"
