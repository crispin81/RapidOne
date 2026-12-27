#!/usr/bin/env bash
# The bundled AI models out of the public 1.3.3 AppImage, for a build machine with an empty models/.
# fetch-models can't fetch MoGe-2 any more (its Hugging Face links answer 404 since 1.3.3 was made), and
# this way a build carries exactly the models already released. Files in models/ already are left alone.
# x86_64 Linux only (it unpacks the AppImage). A release with new models: change the version and SHA-256.
set -euo pipefail
version=v1.3.3
sha=616024ee0f230e4902d165ea9733c5267d26215a1972def5ed722d68df679c88
here="$(cd "$(dirname "$0")/.." && pwd)"
dir="$(mktemp -d)"
curl -fsSL --retry 3 -o "$dir/app" "https://github.com/crispin81/RapidOne/releases/download/$version/RapidOne_linux_x86_64.AppImage"
echo "$sha  $dir/app" | sha256sum -c
chmod +x "$dir/app"
(cd "$dir" && ./app --appimage-extract 'usr/lib/RapidOne/models/*' >/dev/null)
mkdir -p "$here/models"
for f in "$dir"/squashfs-root/usr/lib/RapidOne/models/*; do
  [ -e "$here/models/$(basename "$f")" ] || cp "$f" "$here/models/"
done
# Everything the installer bundles must be there now.
node -e '
  const c = require(process.argv[1] + "/src-tauri/tauri.release.conf.json"), fs = require("fs");
  const gone = Object.keys(c.bundle.resources).filter((k) => k.startsWith("../models/") && !fs.existsSync(process.argv[1] + "/src-tauri/" + k));
  if (gone.length) { console.error("Missing:", gone.join(", ")); process.exit(1); }' "$here"
rm -r "$dir"
ls -l "$here/models"
