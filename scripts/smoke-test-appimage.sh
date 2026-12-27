#!/usr/bin/env bash
# Opens an AppImage on this machine without a real screen, and checks that the window draws, that the
# page runs on the WebKit inside the AppImage, and that closing the window ends everything cleanly.
# Three runs: native Wayland (sway, headless), X11 (Xvfb + openbox) and RAPIDONE_SAFE_DRAWING=1.
# Software drawing only: it says nothing about a real graphics card or speed.
# Usage: scripts/smoke-test-appimage.sh <AppImage> <folder for screenshots and logs>
# Needs (Ubuntu): sway grim xvfb openbox wmctrl xdotool x11-utils imagemagick jq dbus libgl1 libegl1
set -euo pipefail
image="$(realpath "$1")"
mkdir -p "$2"; out="$(realpath "$2")"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
chmod +x "$image"
(cd "$work" && "$image" --appimage-extract >/dev/null)
app="$work/squashfs-root"
bad=0
fail() { echo "FAIL ($mode): $*"; bad=1; }

# The app's own processes: everything started from the unpacked AppImage.
running() { for p in /proc/[0-9]*; do case "$(readlink "$p/exe" 2>/dev/null)" in "$app"/*) echo "${p#/proc/}";; esac; done; }

shot() { if [ "$mode" = wayland ]; then grim "$1"; else import -window root "$1"; fi; }
window() {
  if [ "$mode" = wayland ]; then swaymsg -t get_tree | jq -e '[.. | objects | select(.pid? and .name? == "RapidOne")] | length > 0' >/dev/null
  else wmctrl -l | grep -q RapidOne; fi
}
close_window() { if [ "$mode" = wayland ]; then swaymsg '[title="^RapidOne$"] kill' >/dev/null; else wmctrl -c RapidOne; fi; }

run() {
  mode="$1"; shift
  echo "== $mode"
  export HOME="$work/home-$mode" XDG_RUNTIME_DIR="$work/run-$mode"
  mkdir -p "$HOME"; mkdir -m 700 "$XDG_RUNTIME_DIR"
  unset WAYLAND_DISPLAY DISPLAY SWAYSOCK
  if [ "$mode" = wayland ]; then
    printf 'output HEADLESS-1 resolution 1920x1080\n' > "$work/sway.conf"
    WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 sway -c "$work/sway.conf" >"$out/$mode-desktop.log" 2>&1 &
    desktop=$!
    for _ in $(seq 40); do s="$(ls "$XDG_RUNTIME_DIR" | grep -E '^wayland-[0-9]+$' || true)"; [ -n "$s" ] && break; sleep 0.25; done
    export WAYLAND_DISPLAY="$s"; SWAYSOCK="$(ls "$XDG_RUNTIME_DIR"/sway-ipc.*)"; export SWAYSOCK
  else
    Xvfb :77 -screen 0 1920x1080x24 >"$out/$mode-desktop.log" 2>&1 &
    desktop=$!
    export DISPLAY=:77; sleep 2
    openbox >>"$out/$mode-desktop.log" 2>&1 &
  fi

  env "$@" dbus-run-session -- "$app/AppRun" >"$out/$mode-app.log" 2>&1 &
  launcher=$!
  for _ in $(seq 120); do window && break; sleep 0.5; done
  if window; then echo "window open"; else fail "no window after 60 s"; fi
  sleep 15
  shot "$out/$mode.png"

  # Drawn at all: a blank window is one colour, a see-through one shows the empty desktop.
  colours="$(identify -format %k "$out/$mode.png")"
  echo "colours on screen: $colours"
  [ "$colours" -ge 200 ] || fail "the window looks blank"

  web=""; for p in $(running); do [ "$(basename "$(readlink /proc/"$p"/exe)")" = WebKitWebProcess ] && web="$p"; done
  if [ -z "$web" ]; then fail "no WebKitWebProcess from the AppImage"
  else
    lib="$(grep -o '/.*libwebkit2gtk-4\.1\.so[^ ]*' /proc/"$web"/maps | sort -u)"
    echo "page runs on: ${lib#"$work"/}"
    case "$lib" in "$app"/*) ;; *) fail "WebKit isn't the AppImage's own";; esac
  fi

  close_window || fail "couldn't ask the window to close"
  for _ in $(seq 40); do [ -z "$(running)" ] && break; sleep 0.5; done
  left="$(running)"
  if [ -n "$left" ]; then fail "still running 20 s after closing: $(for p in $left; do readlink /proc/"$p"/exe; done | tr '\n' ' ')"; kill $left || true
  else echo "closed, nothing left running"; fi
  code=0; wait "$launcher" || code=$?
  [ "$code" = 0 ] || fail "exit code $code"
  if grep -iE 'EGL_BAD|segfault|core dumped|protocol error|could not create.*EGL' "$out/$mode-app.log"; then fail "errors in the log (above)"; fi
  kill "$desktop" 2>/dev/null || true; wait "$desktop" 2>/dev/null || true
}

run wayland _=_
run x11 _=_
run safe RAPIDONE_SAFE_DRAWING=1
[ "$bad" = 0 ] && echo "All three runs passed." || exit 1
