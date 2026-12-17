import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { defaultsFor } from "./adjustments";
import type { Snapshot } from "./history";
import {
  DEFAULT_TIMELAPSE,
  deflickerOffsets,
  deflickerTarget,
  naturalCompare,
  parseTimelapse,
  rampSequence,
  RAMP_SLIDERS,
  rampValues,
  timelapseText,
  withRampValue,
  type TimelapseFile,
  DEFAULT_VIDEO,
  type VideoSettings,
} from "./timelapse";
import { backupTimelapse, measureBrightness, readTimelapse, writeTimelapse } from "./timelapseApi";
import type { PhotoInfo } from "./types";

/** Frames measured per call (the bar on the timeline moves on between them). */
const MEASURE_CHUNK = 24;

interface Options {
  /** Timelapse is the home mode. Nothing here runs otherwise (photography and astro never see it). */
  active: boolean;
  folder: string | null;
  photosByPath: Record<string, PhotoInfo>;
  /** Changes whenever any photo's edit changes (App's edit maps), so the ramp can follow its keyframes. */
  editsVersion: unknown;
  snapshotOf: (path: string) => Snapshot;
  restore: (path: string, snap: Snapshot) => void;
  /** Reads the frames' saved edits into the app (once each), so the ramp never works from an edit not read yet. */
  loadEdits: (paths: string[]) => Promise<void>;
  asShot: Record<string, { temperature: number; tint: number }>;
}

export interface TimelapseState {
  file: TimelapseFile;
  /** Every frame in the folder, in order (natural sort by file name). */
  frames: PhotoInfo[];
  keyframes: Set<string>;
  toggleKeyframe: (path: string) => void;
  /** An edit on a frame that isn't a keyframe makes it one (Chris's plan: no question asked). */
  markKeyframe: (path: string) => void;
  /** Makes a frame a keyframe, or not (5 stars on or off, Chris 16 Dec). */
  setKeyframe: (path: string, on: boolean) => void;
  rampValues: Record<string, number>;
  setRamp: (id: string, value: number) => void;
  /** Held key + arrows / wheel on a Ramp slider (steps of its step, or coarse step), or reset. */
  adjustRamp: (id: string, steps: number, coarse: boolean, reset: boolean) => void;
  /** Per frame: measured brightness (stops), and Deflicker's target line (only with Deflicker on). */
  brightness: (number | null)[];
  target: (number | null)[] | null;
  measuring: { done: number; total: number } | null;
  /** Render's settings (1080p / 4K, where the video frame sits). */
  video: VideoSettings;
  setVideo: (change: Partial<VideoSettings>) => void;
  /** Runs the ramp now (not waiting for its pause), so a render starts from every frame's latest edit. */
  settle: () => Promise<SettleResult>;
  /** What the ramp is doing, for the timeline's note (Chris, 16 Dec: visual feedback): waiting for the
   *  pause after a change, blending, or done (how many frames changed; shown for a moment). */
  blend: { phase: "blending" | "done"; frames: number } | null;
  /** Two or more keyframes, and they, their edits or the Ramp sliders changed since the last Prepare. */
  stale: boolean;
}

/** What a forced blend found and did: frames in the folder, keyframes among them, frames it changed. */
export interface SettleResult {
  frames: number;
  keyframes: number;
  changed: number;
}

/** How long "blended" stays on the timeline. */
const BLEND_DONE_MS = 2500;

export function useTimelapse({ active, folder, photosByPath, editsVersion, snapshotOf, restore, loadEdits, asShot }: Options): TimelapseState {
  const [file, setFile] = useState<TimelapseFile>(DEFAULT_TIMELAPSE);
  // The folder whose timelapse.json has been read (nothing is written before then).
  const [loadedFor, setLoadedFor] = useState<string | null>(null);
  const [measuring, setMeasuring] = useState<{ done: number; total: number } | null>(null);

  const frames = useMemo(
    () => (active ? Object.values(photosByPath).sort((a, b) => naturalCompare(a.fileName, b.fileName)) : []),
    [active, photosByPath],
  );
  const framePaths = useMemo(() => frames.map((f) => f.path), [frames]);

  // The folder's settings, read when timelapse opens a folder.
  useEffect(() => {
    if (!active || !folder) return;
    let live = true;
    setLoadedFor(null);
    void readTimelapse(folder)
      .catch(() => null)
      .then((text) => {
        if (!live) return;
        setFile(parseTimelapse(text));
        setLoadedFor(folder);
      });
    return () => {
      live = false;
    };
  }, [active, folder]);

  // Saved a moment after each change.
  useEffect(() => {
    if (!active || !folder || loadedFor !== folder) return;
    const t = window.setTimeout(() => void writeTimelapse(folder, timelapseText(file)).catch(() => undefined), 300);
    return () => window.clearTimeout(t);
  }, [active, folder, loadedFor, file]);

  // Every frame's saved edit, read once the folder's frames are known.
  const framesKey = framePaths.join("\n");
  useEffect(() => {
    if (!active || !folder || loadedFor !== folder || framePaths.length === 0) return;
    // For the timeline's lines (Prepare reads them again itself, so it never waits on this).
    void loadEdits(framePaths).catch(() => undefined);
    // framesKey stands for framePaths.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, folder, loadedFor, framesKey, loadEdits]);

  // Brightness: each frame's camera picture measured once (kept in timelapse.json by file name).
  useEffect(() => {
    if (!active || !folder || loadedFor !== folder) return;
    const known = file.brightness ?? {};
    const todo = frames.filter((f) => !(f.fileName in known));
    if (todo.length === 0) return;
    let live = true;
    void (async () => {
      setMeasuring({ done: 0, total: todo.length });
      for (let i = 0; i < todo.length && live; i += MEASURE_CHUNK) {
        const chunk = todo.slice(i, i + MEASURE_CHUNK);
        const got = await measureBrightness(chunk.map((f) => f.path)).catch(() => []);
        if (!live) return;
        const names = new Map(chunk.map((f) => [f.path, f.fileName]));
        setFile((prev) => {
          const b = { ...(prev.brightness ?? {}) };
          for (const g of got) {
            const name = names.get(g.path);
            if (name && g.ev !== null) b[name] = { size: g.size, ev: Math.round(g.ev * 1000) / 1000 };
          }
          return { ...prev, brightness: b };
        });
        setMeasuring({ done: Math.min(todo.length, i + chunk.length), total: todo.length });
      }
      if (live) setMeasuring(null);
    })();
    return () => {
      live = false;
      setMeasuring(null);
    };
    // Only when the folder or its frames change: the measuring itself fills file.brightness.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active, folder, loadedFor, framesKey]);

  const keyframes = useMemo(() => {
    const names = new Set(file.keyframes);
    return new Set(frames.filter((f) => names.has(f.fileName)).map((f) => f.path));
  }, [file.keyframes, frames]);

  const brightness = useMemo(() => frames.map((f) => file.brightness?.[f.fileName]?.ev ?? null), [frames, file.brightness]);
  const target = useMemo(() => (file.deflicker > 0 ? deflickerTarget(brightness, file.window) : null), [brightness, file.deflicker, file.window]);

  const nameOf = useCallback((path: string) => photosByPath[path]?.fileName ?? null, [photosByPath]);
  const toggleKeyframe = useCallback(
    (path: string) => {
      const name = nameOf(path);
      if (!name) return;
      setFile((prev) => ({ ...prev, keyframes: prev.keyframes.includes(name) ? prev.keyframes.filter((k) => k !== name) : [...prev.keyframes, name] }));
    },
    [nameOf],
  );
  const markKeyframe = useCallback(
    (path: string) => {
      const name = nameOf(path);
      if (!name) return;
      setFile((prev) => (prev.keyframes.includes(name) ? prev : { ...prev, keyframes: [...prev.keyframes, name] }));
    },
    [nameOf],
  );
  const setKeyframe = useCallback(
    (path: string, on: boolean) => {
      const name = nameOf(path);
      if (!name) return;
      setFile((prev) => {
        const has = prev.keyframes.includes(name);
        if (has === on) return prev;
        return { ...prev, keyframes: on ? [...prev.keyframes, name] : prev.keyframes.filter((k) => k !== name) };
      });
    },
    [nameOf],
  );
  const setRamp = useCallback((id: string, value: number) => setFile((prev) => withRampValue(prev, id, value)), []);
  const adjustRamp = useCallback((id: string, steps: number, coarse: boolean, reset: boolean) => {
    const def = RAMP_SLIDERS.find((d) => d.id === id);
    if (!def) return;
    setFile((prev) => {
      const now = rampValues(prev)[id];
      return withRampValue(prev, id, reset ? def.neutral : now + steps * (coarse ? def.coarseStep : def.step));
    });
  }, []);

  // The ramp: once the edits are read, and again a moment after any keyframe's edit or a Ramp slider
  // changes. Only frames whose edit would change are written (through App's usual .rpd writer).
  const backedUp = useRef<string | null>(null);
  const live = useRef({ snapshotOf, restore, asShot });
  live.current = { snapshotOf, restore, asShot };
  const [blend, setBlend] = useState<TimelapseState["blend"]>(null);
  // Nothing blends by itself (Chris, 16 Dec: "don't do anything until prepare button is clicked"): Prepare
  // runs `settle`. `stale` says whether the keyframes, their edits or the Ramp sliders changed since.
  const signatureNow = () => {
    const keyList = framePaths.filter((p) => keyframes.has(p));
    return JSON.stringify([framePaths.length, keyList, keyList.map((p) => live.current.snapshotOf(p)), file.smoothing, file.deflicker, file.window, brightness]);
  };
  const preparedSig = useRef<string | null>(null);
  const stale = useMemo(
    () => keyframes.size >= 2 && signatureNow() !== preparedSig.current,
    // editsVersion: a keyframe's edit changed (snapshotOf reads it through a ref); blend: after a Prepare.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [framePaths, keyframes, brightness, file.smoothing, file.deflicker, file.window, editsVersion, blend],
  );
  const signatureRef = useRef(signatureNow);
  signatureRef.current = signatureNow;
  // "Blended" for a moment, then gone (a waiting or new blend replaces it).
  useEffect(() => {
    if (blend?.phase !== "done") return;
    const t = window.setTimeout(() => setBlend((b) => (b?.phase === "done" ? null : b)), BLEND_DONE_MS);
    return () => window.clearTimeout(t);
  }, [blend]);
  // Leaving timelapse or the folder: nothing left showing.
  useEffect(() => {
    if (!active || !folder) setBlend(null);
  }, [active, folder]);
  // Prepare / Render: every frame's saved edit read first (whether or not the folder's read has finished),
  // then the blend run now, forced (not skipped as already done). Returns what it found and did.
  const settleLive = useRef({ framePaths, keyframes, brightness, file, folder, active, loadEdits });
  settleLive.current = { framePaths, keyframes, brightness, file, folder, active, loadEdits };
  const settle = useCallback(async (): Promise<SettleResult> => {
    const { framePaths: paths, active: on, folder: dir, loadEdits: load } = settleLive.current;
    if (!on || !dir || paths.length === 0) return { frames: 0, keyframes: 0, changed: 0 };
    await load(paths).catch(() => undefined);
    // Read again: the keyframes or settings may have changed while the edits were read.
    const { keyframes: keys, brightness: bright, file: f, framePaths: now } = settleLive.current;
    const keyList = now.filter((p) => keys.has(p));
    if (keyList.length < 2) {
      setBlend(null);
      return { frames: now.length, keyframes: keyList.length, changed: 0 };
    }
    setBlend({ phase: "blending", frames: now.length - keyList.length });
    if (backedUp.current !== dir) {
      await backupTimelapse(now).catch(() => 0);
      backedUp.current = dir;
    }
    const offsets = deflickerOffsets(bright, f.window, f.deflicker / 100, (i) => keys.has(now[i]));
    const { snapshotOf: snapOf, restore: put, asShot: shot } = live.current;
    const neutralOf = (frame: string, id: string) => (id === "temperature" || id === "tint" ? shot[frame]?.[id] : defaultsFor(frame)[id]);
    let changed = 0;
    for (const [path, snap] of rampSequence(now, keys, snapOf, f.smoothing, neutralOf, offsets)) {
      if (JSON.stringify(snapOf(path)) !== JSON.stringify(snap)) {
        put(path, snap);
        changed++;
      }
    }
    preparedSig.current = signatureRef.current();
    setBlend({ phase: "done", frames: changed });
    return { frames: now.length, keyframes: keyList.length, changed };
  }, []);
  const setVideo = useCallback((change: Partial<VideoSettings>) => setFile((prev) => ({ ...prev, video: { ...(prev.video ?? DEFAULT_VIDEO), ...change } })), []);

  return {
    file,
    frames,
    keyframes,
    toggleKeyframe,
    markKeyframe,
    setKeyframe,
    rampValues: useMemo(() => rampValues(file), [file]),
    setRamp,
    adjustRamp,
    brightness,
    target,
    measuring,
    video: file.video ?? DEFAULT_VIDEO,
    setVideo,
    settle,
    blend,
    stale,
  };
}
