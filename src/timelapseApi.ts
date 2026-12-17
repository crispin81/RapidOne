import { invoke } from "@tauri-apps/api/core";
import type { RenderSettings } from "./api";

/** Timelapse mode's calls to timelapse.rs. */

/** The folder's `sidecars/timelapse.json` text, or null when it has none yet. */
export function readTimelapse(folder: string): Promise<string | null> {
  return invoke("timelapse_read", { folder });
}

export function writeTimelapse(folder: string, contents: string): Promise<void> {
  return invoke("timelapse_write", { folder, contents });
}

/** Copies the frames' `.rpd` files into `sidecars/timelapse-backup/` once, before the ramp first writes them. */
export function backupTimelapse(photos: string[]): Promise<number> {
  return invoke("timelapse_backup", { photos });
}

export interface FrameBrightness {
  path: string;
  size: number;
  /** log2 of the camera picture's mean luminance; null when it couldn't be read. */
  ev: number | null;
}

/** Each frame's brightness, from its camera picture. */
export function measureBrightness(paths: string[]): Promise<FrameBrightness[]> {
  return invoke("timelapse_brightness", { paths });
}

/** Timelapse's testing access, saved in the app's data folder (every run on this computer shares it). */
export function timelapseAccess(): Promise<boolean> {
  return invoke("timelapse_access");
}

/** Checks a typed code (only its fingerprint is in the app); when right, it's remembered on this computer. */
export function timelapseAccessTry(code: string): Promise<boolean> {
  return invoke("timelapse_access_try", { code });
}

/** Starts a video of `total` frames in the frames' folder (1080p, or 4K with `uhd`). Returns its file name. */
export function timelapseRenderStart(folder: string, total: number, uhd: boolean, fps: number, colour: string, portrait = false, saveTo: string | null = null, quality: "standard" | "high" = "standard"): Promise<string> {
  return invoke("timelapse_render_start", { folder, total, uhd, fps, colour, portrait, saveTo, quality });
}

/** Renders frame `index` with its edit, cut to the video frame, into the video. Returns how many frames are in. */
export function timelapseRenderFrame(index: number, path: string, settings: RenderSettings, frame: { x: number; y: number }): Promise<number> {
  return invoke("timelapse_render_frame", { index, path, settings, frame });
}

/** Every frame in: the video is finished and named. Returns the file written. */
export function timelapseRenderFinish(): Promise<string> {
  return invoke("timelapse_render_finish");
}

export function timelapseRenderCancel(): Promise<void> {
  return invoke("timelapse_render_cancel");
}

/** Frames whose file is far smaller than the others (a copy cut short): their names. */
export function timelapseShortFrames(paths: string[]): Promise<string[]> {
  return invoke("timelapse_short_frames", { paths });
}
