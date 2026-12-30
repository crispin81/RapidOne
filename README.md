<p align="center"><img src="src-tauri/icons/rapidone-icon.svg" alt="RapidOne" width="128" height="128"></p>

# RapidOne – RAW Editor for the future

A RAW photo editor for working photographers: cull, edit and retouch a whole shoot in one
app, entirely on your own computer. Aftershoot-style AI editing that learns your style,
Evoto-style AI portrait retouching, and its own RAW engine. No uploads, no accounts. Edits
are non-destructive and the RAW files are never changed.

<p align="center"><img src="docs/tagline.svg" alt="This isn't a free alternative to Lightroom, it's a better alternative to Lightroom that just happens to be free :)" width="760"></p>


Part of a family of apps by Chris Cork Photography: RapidOne brings
[RapidCulling](https://github.com/crispin81/RapidCulling) and
[RapidRetouch](https://github.com/crispin81/RapidRetouch) together with a new RAW editor.

> **Actively developed: expect frequent updates.**

**New to RapidOne? Watch the videos:**

[![RapidOne: Top 10 Features (Linux, Mac & Windows)](docs/video-thumbnail-top10.jpg)](https://youtu.be/G77bl5J13ZE)

[![I Built a Free Lightroom Alternative for the Future (Linux, Mac & Windows)](docs/video-thumbnail.jpg)](https://www.youtube.com/watch?v=-kDEFfUwWlI&list=PLC5lWfy1MHI8)

<details>
<summary><strong>Recent Changes</strong></summary>

**[⬇ Download the latest version](https://github.com/crispin81/RapidOne/releases/latest)**

- **2026-12-31 (v1.5.0, all desktop platforms):** **Timelapse mode** is out, with no access code: edit a few key frames, press Prepare and RapidOne blends the settings across the whole sequence, then Render makes the video (landscape or portrait, 1080p or 4K, 24 to 60 frames a second). A timeline shows each frame's brightness, and Deflicker evens out small jumps. Holy Grail, for day-to-night sequences, is coming soon. **Astrophotography:** a **Cube effect** in 3D Fly-through, All 3 in one video, and Zoom back out; Shadows in Edit now lifts faint nebula and leaves the sky alone, so **astro edits that already use Shadows will look different**; and Stretch eases bright cores into white instead of cutting them off. **Windows:** if the graphics driver can't run Vulkan, RapidOne can now use DirectX 12 (tested on an NVIDIA card so far). The Android app is unchanged.
- **2026-12-27 (v1.4.1, all desktop platforms):** **Retouch:** settings for each person when a photo has more than one face, Hands (soften veins and knuckles), Liquify brushes, and Face shape sliders including left and right eye and double chin. **Editing:** a BW button in Definition that keeps the Colour Mixer's Luminance sliders working, and a gentler Rotate. **Astrophotography:** if you own RC Astro's NoiseXTerminator, StarXTerminator or BlurXTerminator, a small RC button in Stretch uses it in place of RapidOne's own tool. **Older Windows PCs:** the setup installs **RapidOne Legacy** on processors without AVX2, where RapidOne couldn't open before. **Stability:** on Windows and Linux the graphics card is tested safely the first time you open this version, AI tools on the processor give their memory back after each use, and Creative frees the graphics card when you leave it. The Android app is unchanged.
- **2026-12-24 (v1.4.0, all desktop platforms):** **Astrophotography mode** is out, with no access code: stack deep-space photos (Seestar and DwarfLab sessions included), stretch them, then edit the nebula and stars on separate layers or make a 3D Fly-through video. New since the 1.3.3 test version: combine broadband with dual-band stacks, Natural or Vivid colour, a Gold look for dual-band, rotate buttons, and profiles and presets on finished pictures. **Editing:** Highlights brings back more in very bright areas, Shadows adapts to each photo, and Contrast keeps detail in whites and colour in sunsets, so **photos you have already edited can look slightly different**. **The Works** applies your style, straightens and adds a People mask to every photo. Presets now save panels you've reset, and no longer save Keystone. GPU (Smarter) Remove no longer leaves a faint ghost beside people, or graphics memory stuck after a failed removal, and on Linux it warns when the graphics card is short of memory. Canon mRAW files open correctly (#11). Closing no longer shows a Retouch saving message when there's nothing to save, and an occasional crash on closing is fixed on Linux. Timelapse (1.5, New Year's Eve) is still behind its access code, and the Android app is unchanged.
- **2026-12-17 (v1.3.3, all desktop platforms):** New masks: **Luminosity**, **Colour**, **Object**, **People parts** (skin, hair, clothes and more) and **Sky**, and People and Parts masks can pick one person at a time. Drag outside a radial mask to rotate it. **Colour labels** (right-click or keys 6 to 9, with a filter). **Upscale** 1.5x / 2x from the right-click menu (RAW to linear DNG). The vignette follows the crop. Stepping quickly through big folders no longer fills the memory (fixes crashes on 16 GB machines), editing carries on with the processor when the graphics card runs out of memory, and there is an app log and a **Report a bug** button. Cull's magnifier loads full size as you move. Retouch no longer gets stuck on folder names with letters like Ç (#10). Mac: the Edit menu acts on photos (#8). **Coming soon:** Astrophotography (1.4, Christmas Eve) and Timelapse (1.5, New Year's Eve) are already inside, behind an access code for further testing and development.
- **2026-12-05 (v1.3.2, all desktop platforms):** **Streaming** now has **Cull** as well as Edit: switch with Cull | Edit at the top, and the big photo takes the phone page's gestures (swipe between photos, pinch to zoom). **Paste** never locks editing: pasted photos update in the background, nearest first, and pasting with nothing to paste to says so. Masks, Remove, Patch and the Bokeh brush now show the photo as edited (crop, rotation, keystone). Only one photo tool is open at a time. Shift locks a linear gradient to 45° steps. Clone's Feather updates live. Bokeh: no dark block behind a near, see-through blur. Remove: no cyan flash while the brush works, and no words box on GPU (Smarter). Windows: GPU (Smarter) runs at 1024 px so it stays in the graphics card's memory (much faster).
- **2026-11-29 (v1.3.1, all desktop platforms):** New **RapidOne Streaming**: click the QR button beside RAW / Creative, scan it with a tablet's camera (or type the address and 6-digit code on a laptop), and Edit and Creative open in its web browser while your computer does all the processing, with pinch to zoom and swipe between photos. Both devices just need to be on the same home network; on Linux, if ufw or firewalld is on, the pop-up shows the one command that lets the tablet connect. **Bokeh** gets a Keep sharp / Blur / Erase brush, Protect subject and Refine edges, cleaner subject edges and smoother zooming. RAWs start at Sharpen 40 (existing edits unchanged), skin is a touch warmer, and zoom from 200% shows whole pixels. Every brush shares the same keys (`[` / `]` size, Shift for feather, Space to pan). Retouch: no faint square round a retouched face, the Presets menu stays on screen, and presets import and export. Also: import/export learned styles, the Depth Scope loads ahead, and Windows no longer tests every graphics device at launch.
- **2026-11-24 (v1.3.0, all desktop platforms):** A new **Creative** panel in Edit works out the 3D shape of the scene from the photo: see it as a point cloud in the Depth Scope, add lens-aware **Bokeh**, depth and ground **Fog**, and **Relight** with studio lights (softbox, umbrella, beauty dish, strip box and more) or the sun and moon placed in a 3D view. **Remove: GPU (Smarter)** rebuilds what was behind an object on your graphics card (a one-time download: 4.4 GB on Windows and Linux, 7.9 GB on a Mac). Numbered pins undo one removal at a time. **Retouch: Hair remove (beta)** takes out stray hairs. Kodak DCR RAWs open, and TIFF export is tagged sRGB at 300 ppi with the camera's details. Fixes: straightening turning some straight photos, and filtering the filmstrip sending Edit back home.
- **2026-11-13 (v1.2.2, all desktop platforms):** People Mask: one button finds the people in every photo in a folder, and their Exposure and Contrast sit in the main panel (Shift+P). Clipped highlights such as stage lights and specular highlights are rebuilt from the colour round them instead of turning into hard white patches. Fixes: Apply Style freezing on big folders, photos turning black at very high Kelvin with a tint, styles overshooting on photos unlike any they learned from, Cull on folders of 2000+ photos, a crash on closing with NVIDIA on Linux, and straightening that over-rotated portraits. Previews keep coming while a style trains, and the Style and People mask buttons fill as they work. ⚠️ **Linux AppImage needs glibc 2.39 or newer.** That's Ubuntu 24.04+, Linux Mint 22+, Fedora 40+, Debian 13+, or an up-to-date Arch or Manjaro. To check yours, open a terminal and run `ldd --version`. On older systems the AppImage won't start, and you'll see an error mentioning `GLIBC_2.38`, `GLIBC_2.39` or `GLIBCXX_3.4.32`.
- **2026-11-01 (v1.2.1, all desktop platforms):** Windows, Mac and Linux move to 1.2.1 together. Fixes a hang in sharp previews, AI Noise running again on every render when zoomed in, white patches in bright skies, and a stretch on crop and on coming back to Edit. Sharper drags when zoomed in, Retouch keeps its zoom while preparing, and both Windows installers include DirectML.dll.
- **2026-11-01 (v1.2.0, Windows and Mac):** Colour noise reduction, on by default for RAW files, with its slider behind a Legacy noise button. A white balance eyedropper with an R G B readout, and Defringe with its own eyedropper. Fit renders at your screen's resolution, Sharpen is refitted and goes below 0 to soften, panning is sharper, and the home screen says when an update is out. Linux 1.2.0 to follow.
- **2026-10-30 (v1.1.0, all platforms):** Mac moves to 1.1.0, with the GPU render engine on Metal. Every platform is rebuilt with three fixes: the Curves histogram stays up while you drag, switching folder while one is reading no longer mixes the two, and a × on the loading bar stops a folder read
- **2026-10-30 (v1.1.0, Windows):** The GPU render engine comes to Windows (10 and 11, 64-bit), along with the smoother slider previews and the faster Backdrop. The GPU light is right from the moment the app opens, and the installers show the RapidOne logo
- **2026-10-27 (v1.1.0, Linux):** A new GPU render engine: editing, zoom and export on your graphics card, with the processor as a fallback, and a GPU: Yes / No light in the title bar. Touchpad pinch zooms the photo (not the whole window), smoother slider previews (no wobble, blocky frames or white edge line), and Retouch's Backdrop is faster with no halo round hair edges and loose curls.
- **2026-10-25 (v1.0.0):** Now on Mac (Apple Silicon): a .dmg, with AI Denoise on the Mac's graphics
- **2026-10-25 (v1.0.0):** Now on Windows (10 and 11, 64-bit): a setup .exe and an .msi. And RapidCull for Android: cull on your phone, offline too, synced with RapidOne
- **2026-10-24 (v1.0.0):** First release, for Linux: Cull, Edit and Retouch in one app, RapidOne's own RAW engine, Aftershoot-style AI editing that learns your style, Evoto-style retouching, masks, AI Erase, Patch, AI Denoise and Lightroom XMP support

</details>

## Download

**[⬇ Download the latest version](https://github.com/crispin81/RapidOne/releases/latest)**

| | |
|---|---|
| **Linux** | [![AppImage](https://img.shields.io/badge/AppImage-3ee6ff?style=for-the-badge)](https://github.com/crispin81/RapidOne/releases/latest/download/RapidOne_linux_x86_64.AppImage) [![.deb](https://img.shields.io/badge/.deb-3ee6ff?style=for-the-badge)](https://github.com/crispin81/RapidOne/releases/latest/download/RapidOne_linux_amd64.deb)<br>AppImage: any recent distribution · .deb: Ubuntu, Mint, Pop!_OS, Debian |
| **Windows** (10 and 11, 64-bit) | [![Setup .exe](https://img.shields.io/badge/Setup%20.exe-3ee6ff?style=for-the-badge)](https://github.com/crispin81/RapidOne/releases/latest/download/RapidOne_windows_x64_setup.exe) [![.msi](https://img.shields.io/badge/.msi-3ee6ff?style=for-the-badge)](https://github.com/crispin81/RapidOne/releases/latest/download/RapidOne_windows_x64.msi) |
| **Mac** (Apple Silicon, macOS 13 Ventura or later) | [![.dmg](https://img.shields.io/badge/.dmg-3ee6ff?style=for-the-badge)](https://github.com/crispin81/RapidOne/releases/latest/download/RapidOne_mac_apple_silicon.dmg) |
| **Meta VR glasses** | Coming soon |
| **Android** (RapidCull, phone culling) | [![APK](https://img.shields.io/badge/APK-3ee6ff?style=for-the-badge)](https://github.com/crispin81/RapidOne/releases/latest/download/RapidCull_android.apk) |

> ⚠️ **Linux AppImage needs glibc 2.39 or newer.** That's Ubuntu 24.04+, Linux Mint 22+, Fedora 40+, Debian 13+, or an up-to-date Arch or Manjaro. To check yours, open a terminal and run `ldd --version`. On older systems the AppImage won't start, and you'll see an error mentioning `GLIBC_2.38`, `GLIBC_2.39` or `GLIBCXX_3.4.32`.

## Installing on Linux

Works on Ubuntu 24.04 or newer, Linux Mint 22, Pop!_OS 24.04, Fedora 40+, Debian 13, Arch,
Omarchy, EndeavourOS, openSUSE Tumbleweed and other recent distributions (64-bit). Older
releases such as Ubuntu 22.04 aren't supported.

**Troubleshooting: the AppImage won't start, or says `GLIBC_2.38`, `GLIBC_2.39` or
`GLIBCXX_3.4.32` not found.** Your system's glibc is older than 2.39, which RapidOne needs.
Run `ldd --version`: the number at the end of the first line is your glibc version. On
Ubuntu 22.04, Debian 12, Linux Mint 21 or older, the only fix is upgrading to a newer
release of your distribution (Ubuntu 24.04, Debian 13, Mint 22).

**AppImage** (any distribution): make it executable, then run it:

```sh
chmod +x RapidOne_linux_x86_64.AppImage
./RapidOne_linux_x86_64.AppImage
```

On **Ubuntu 24.04 and newer** an AppImage needs FUSE 2, which isn't installed by default.
If it doesn't start, install it once:

```sh
sudo apt install libfuse2t64
```

To have RapidOne in your applications menu with its icon, open the AppImage with
[Gear Lever](https://flathub.org/apps/it.mijorus.gearlever) or AppImageLauncher, which add
it for you.

**.deb** (Ubuntu, Mint, Pop!_OS, Debian): installs RapidOne with a menu entry and icon, and
uninstalls cleanly. No FUSE needed:

```sh
sudo apt install ./RapidOne_linux_amd64.deb
```

**If the window comes up blank or the app closes straight away** (some graphics drivers),
start it once in safe drawing mode, which is slower but works everywhere:

```sh
RAPIDONE_SAFE_DRAWING=1 ./RapidOne_linux_x86_64.AppImage
```

**Culling from your phone:** if your phone can't find the computer, your firewall may be
blocking it. Allow ports 47811–47850 on your home network, for example with ufw:

```sh
sudo ufw allow from 192.168.0.0/16 to any port 47811:47850 proto tcp
```

**First time you open Retouch**, it downloads its AI engine once (about 1 GB) and shows
its progress. Edit's AI tools are already in the download and work offline straight away.

These builds aren't code-signed yet, so your system may warn that the publisher is
unverified. That's expected, not a sign anything's wrong.

## Installing on Windows

Works on Windows 10 and 11 (64-bit). Run the **setup .exe** (or the **.msi**, if you prefer
it or install software for several people). On an older PC, use the setup: it
checks the processor and installs **RapidOne Legacy** if it has no AVX2 (most from before about 2013).

The installer isn't code-signed yet, so Windows may show **"Windows protected your PC"**.
Click **More info**, then **Run anyway**.

**First time you open Retouch**, it downloads its AI engine once (about 1 GB) and shows its
progress. Edit's AI tools are already in the download and work offline straight away.

**Culling from your phone:** if your phone can't find the computer, allow RapidOne through
Windows Firewall when Windows asks, on private (home) networks.

## Installing on Mac

Works on Apple Silicon Macs (M1 and later) with macOS 13 Ventura or later. Open the **.dmg** and
drag **RapidOne** into **Applications**.

The app isn't signed by Apple yet, so the first time you open it macOS says it can't verify it.
Click **Done**, then open **System Settings → Privacy & Security**, scroll down and click
**Open Anyway** next to RapidOne. You only need to do this once. Or, in Terminal:

```
xattr -d com.apple.quarantine /Applications/RapidOne.app
```

**First time you open Retouch**, it downloads its AI engine once (about 1 GB) and shows its
progress. Edit's AI tools are already in the download and work offline straight away.

## RapidCull for Android

Download the .apk on your phone and open it. Android asks you to allow installs from your
browser or file app the first time (it isn't from the Play Store). Then, in RapidOne, open
**Cull**, click **Phone** and scan the QR code from the app to pair them. On the same Wi-Fi the
app downloads folders to cull offline and syncs your stars and picks both ways.

## What it does

**Photography** has three tabs on one folder of photos:

- **Cull**: pick and rate a shoot fast, with near-duplicates grouped (from RapidCulling),
  and cull from your phone on the same Wi-Fi: in its browser, or in the RapidCull Android app,
  which downloads folders to cull offline and syncs your ratings back.
- **Edit**: RapidOne's own RAW engine.
  - White balance, tone (Exposure, Contrast, Highlights, Shadows, Whites, Blacks),
    Texture, Clarity, Dehaze, Vibrance, Saturation, tone curves, colour Mixer, colour
    grading wheels, sharpening, vignette and grain.
  - Crop and straighten, auto level and keystone, lens corrections (Lensfun).
  - Masks: Subject and People (automatic, one person at a time), People parts, Sky, Object,
    Luminosity, Colour, Brush, Linear and Radial, combined and inverted.
  - Erase: drag a box or paint over an object to remove it, or find it by name. GPU (Smarter)
    rebuilds what was behind it on your graphics card (a one-time download). Patch: Heal or
    Clone, Photoshop-style.
  - Creative: the scene's 3D shape from the photo itself, for Bokeh (lens blur), Fog and
    Relight (studio lights, sun and moon placed in a 3D view).
  - Streaming: edit on a tablet or an old laptop in its web browser, over your home
    network, while your computer does the processing. Scan a QR code, nothing to install.
  - AI Denoise, also "Denoise all" for every photo above a chosen ISO.
  - Lightroom compatible: reads Lightroom and Aftershoot XMP edits, including crops and
    gradients, and uses Adobe's camera profiles if you add your own.
  - Aftershoot-style AI editing: it learns your white balance, exposure and look from photos
    you've already edited, then edits a whole shoot evenly in your style. Presets,
    copy/paste and before/after.
  - Export to JPEG or 16-bit TIFF, full size or scaled, with export presets.
- **Retouch**: Evoto-style AI portrait retouching (from RapidRetouch): skin, blemishes,
  wrinkles, eyes, teeth, backdrop, dodge & burn, stray hair removal (beta) and more, as
  sliders on the edited photo.

**Astrophotography** has its own mode, picked on the home screen:

- **Stack**: deep-space FITS or camera RAW files, with darks, flats and bias. Seestar and DwarfLab
  sessions are supported.
- **Stretch**: background, deblur, noise, stars, colour and stretch, for broadband, dual-band and
  SHO data. StarNet 2 and GraXpert are optional downloads.
  If you own RC Astro's XTerminator tools, they can be used here too.
- **Edit**: a 32-bit layered TIFF with the nebula and stars on separate layers, and a 3D
  Fly-through video.

**Timelapse** has its own mode too:

- **Key frames**: edit a few frames, press Prepare, and the settings move smoothly from one to the next.
- **Deflicker** evens out small jumps in brightness between frames.
- **Render** makes an MP4: landscape or portrait, 1080p or 4K, at 24, 25, 30, 50 or 60 frames a second.

Photos never leave your home network.

## Roadmap

**Coming next**

- Holy Grail timelapses: day-to-night sequences with changing exposure
- Plugins: add your own tools

**Future goals**

- Tethered shooting: shoot straight into RapidOne from your camera
- RapidOne on Meta VR glasses

## AI models

Edit's models come in the download.

| Model | Used for | Licence |
|---|---|---|
| BiRefNet lite | Subject mask | MIT |
| LaMa | Erase (fill) | Apache-2.0 |
| MobileSAM | Outlining objects to erase | MIT |
| Grounding DINO tiny | Finding objects by name | Apache-2.0 |
| RapidOne denoise (distilled from SCUNet) | AI Denoise | Apache-2.0 |
| MoGe-2 (ViT-S, ViT-B) | Creative: the scene's 3D shape | MIT (DINOv2 backbone: Apache-2.0) |
| Depth Anything V2 Small | Creative: depth | Apache-2.0 |
| MediaPipe Selfie Multiclass | People parts mask | Apache-2.0 |
| RealPLKSR 2x | Upscale | MIT |
| Depth Anything 3 Mono-Large (optional download) | Creative: High quality depth | Apache-2.0 |
| FLUX.2 Klein 4B + object-remove LoRA (download on first use) | Erase: GPU (Smarter) | Apache-2.0 |

Astrophotography can also download StarNet 2 and GraXpert. They are separate programs with their own
licences, which RapidOne shows you before installing them.

Retouch's models are listed in [RapidRetouch](https://github.com/crispin81/RapidRetouch#ai-models).

## How it's built

- **App:** Tauri 2 + React + TypeScript (`src/`), with the RAW engine in Rust
  (`src-tauri/src/`).
- **Cull** and **Retouch** are the RapidCulling and RapidRetouch apps, embedded as modules.
- AI models run with ONNX Runtime: on the graphics card where it can (WebGPU on Linux,
  DirectML on Windows, CoreML on a Mac), otherwise on the processor.

## Licence

[AGPL-3.0-only](LICENSE). Copyright Chris Cork.

Lens data from [Lensfun](https://lensfun.github.io/) (CC BY-SA 3.0).

If you find it useful, you can buy me a coffee:

[![Buy me a coffee](https://img.buymeacoffee.com/button-api/?text=Buy%20me%20a%20coffee&emoji=%E2%98%95&slug=chriscorkphotography&button_colour=FFDD00&font_colour=000000&font_family=Poppins&outline_colour=000000&coffee_colour=ffffff)](https://buymeacoffee.com/chriscorkphotography)

[chriscorkphotography.co.uk](https://www.chriscorkphotography.co.uk/rapidone-raw-editor-linux)
