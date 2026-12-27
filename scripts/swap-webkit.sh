#!/usr/bin/env bash
# Our own WebKitGTK (build-webkitgtk.sh) into the AppImage. Only inside build-linux-release.sh's container.
#   in <tar.gz>:      replaces Ubuntu's WebKit libraries in the container, where bundling copies them from.
#   check <AppImage>: stops the build unless the packed AppImage carries exactly those files.
set -euo pipefail
lib=/usr/lib/x86_64-linux-gnu
files=(libwebkit2gtk-4.1.so.0 libjavascriptcoregtk-4.1.so.0 webkit2gtk-4.1/WebKitWebProcess
       webkit2gtk-4.1/WebKitNetworkProcess webkit2gtk-4.1/injected-bundle/libwebkit2gtkinjectedbundle.so)
id() { readelf -n "$1" | sed -n 's/.*Build ID: //p'; }

case "$1" in
  in)
    # Same names, so these land on Ubuntu's; the .so.0 links then point at ours.
    tar xzf "$2" -C / --no-same-owner
    for f in "${files[@]}"; do
      [ -n "$(id "$lib/$f")" ] || { echo "No build id: $f" >&2; exit 1; }
      cmp "$lib/$f" <(tar xzOf "$2" "usr/lib/x86_64-linux-gnu/$(realpath --relative-to="$lib" "$lib/$f")")
      if ldd "$lib/$f" | grep 'not found'; then echo "$f lacks a library" >&2; exit 1; fi
    done ;;
  check)
    image="$(realpath "$2")"; dir="$(mktemp -d)"
    (cd "$dir" && "$image" --appimage-extract >/dev/null)
    for f in "${files[@]}"; do
      name="$(basename "$f")"; found=0
      while IFS= read -r -d '' p; do
        found=1
        [ "$(id "$p")" = "$(id "$lib/$f")" ] || { echo "AppImage has another build of $name" >&2; exit 1; }
      done < <(find "$dir/squashfs-root" -name "$name" -print0)
      [ "$found" = 1 ] || { echo "AppImage has no $name" >&2; exit 1; }
    done
    echo "AppImage WebKit confirmed: our own build." ;;
  *) echo "usage: $0 in <tar.gz> | check <AppImage>" >&2; exit 1 ;;
esac
