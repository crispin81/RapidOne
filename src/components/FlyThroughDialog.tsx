import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { save } from "@tauri-apps/plugin-dialog";
import HSlider from "./HSlider";
import VSlider from "./VSlider";
import type { SliderDef as PanelSliderDef } from "../adjustments";
import {
  flythroughCancel,
  flythroughFfmpeg,
  flythroughPrepare,
  flythroughPreview,
  flythroughRelease,
  flythroughRender,
  onFlythroughProgress,
  type FlyThroughFrame,
  type FlyThroughOptions,
  type FlyThroughPrepared,
  type LayerRender,
} from "../api";

/**
 * Astro Edit's 3D Fly-through (Chris, 13 Dec; astroMode.tsx ASTRO_ADDS): the layered TIFF as Edit shows
 * it, turned into a parallax video (flythrough.rs), a landscape one for YouTube and a portrait one for
 * TikTok, Reels and Shorts, saved next to the TIFF. The picture is rendered once when the dialog opens;
 * the preview shows any moment of the clip; the render runs in the engine with a progress bar and Cancel.
 *
 * Its sliders follow Edit's (CLAUDE.md, Chris 1 Dec / 9 Dec): one group, Motion (Shift+M selects it), each
 * slider's letter held with ↑/↓ to change it (Ctrl for the big step, Backspace resets). Depth and Push
 * in are 0 as designed (×1), up for more, down for less; Length is the clip's seconds.
 *
 * Its second style, Cube effect (Chris, 28 Dec; flythrough/cube.rs), picked at the top of the window: the
 * same picture as a glowing cloud in a thin box, turned once all the way round. Everything else works the
 * same; its sliders are Depth, Tilt, Zoom and Length, each style keeping its own.
 */

/** A camera with motion lines (the handover's icon), in the top bar's 14 px look. */
export function FlyThroughIcon({ size = 14 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M1 8h4M2 12h3M1 16h4" />
      <rect x="7" y="7" width="11" height="10" rx="2" />
      <path d="M18 10.5l5-3v9l-5-3" />
    </svg>
  );
}

type Style = "fly" | "cube";
type SliderId = "depth" | "push" | "tilt" | "zoom" | "length";

interface SliderDef {
  id: SliderId;
  key: string;
  label: string;
  min: number;
  max: number;
  step: number;
  big: number;
  reset: number;
  neutral: number;
  title: string;
  show: (v: number) => string;
}

const signed = (v: number) => (v > 0 ? `+${v}` : `${v}`);

const FLY_SLIDERS: SliderDef[] = [
  {
    id: "depth",
    key: "D",
    label: "Depth",
    min: -100,
    max: 100,
    step: 1,
    big: 10,
    reset: 0,
    neutral: 0,
    title: "Depth (parallax): how much nearer gas and stars slide past the faint background. Up for more, down for less; all the way down is a flat pan",
    show: signed,
  },
  {
    id: "push",
    key: "P",
    label: "Push in",
    min: -100,
    max: 100,
    step: 1,
    big: 10,
    reset: 0,
    neutral: 0,
    title: "Push in (dolly): how far the camera moves closer over the clip. Up for more, down for less; all the way down keeps the same distance",
    show: signed,
  },
  {
    id: "length",
    key: "L",
    label: "Length",
    min: 8,
    max: 60,
    step: 1,
    big: 5,
    reset: 20,
    neutral: 8,
    title: "Length: the fly-through's seconds (8 to 60), before the Original reveal",
    show: (v) => `${v} s`,
  },
];

const share = { min: -100, max: 100, step: 1, big: 10, reset: 0, neutral: 0, show: signed };
const CUBE_SLIDERS: SliderDef[] = [
  { ...share, id: "depth", key: "D", label: "Depth", title: "Depth: how deep the cloud is, front to back. Up for deeper, down for flatter" },
  { ...share, id: "tilt", key: "T", label: "Tilt", title: "Tilt: how far the camera rises to look down on the cloud as it turns. Up for more, down for less; all the way down stays level" },
  { ...share, id: "zoom", key: "Z", label: "Zoom", title: "Zoom: how big the cloud is in the video. Up for bigger (the box runs off the sides), down for smaller" },
  { ...FLY_SLIDERS[2], title: "Length: the seconds one full turn takes (8 to 60), before the Original reveal" },
];
const SLIDERS: Record<Style, SliderDef[]> = { fly: FLY_SLIDERS, cube: CUBE_SLIDERS };

// The same sliders as the app's panels draw them (vertical, Edit's look; Chris, 16 Dec), with their
// full names (only three of them).
const panelDefs = (style: Style): Partial<Record<SliderId, PanelSliderDef>> => Object.fromEntries(
  SLIDERS[style].map((d) => [
    d.id,
    {
      id: `${style === "cube" ? "cube" : "flythrough"}-${d.id}`,
      label: d.label,
      code: `Key${d.key}`,
      modifier: "none",
      min: d.min,
      max: d.max,
      step: d.step,
      coarseStep: d.big,
      decimals: 0,
      neutral: d.neutral,
      fullName: true,
      tooltip: d.title,
      format: d.show,
    } satisfies PanelSliderDef,
  ]),
);
const PANEL_DEFS = { fly: panelDefs("fly"), cube: panelDefs("cube") };

/** "O R I G I N A L" in the app's font, white on clear, for the reveal's band (flythrough.rs scales it). */
async function labelPng(): Promise<string | null> {
  try {
    await document.fonts.load('700 120px "Exo 2"');
    const text = "O R I G I N A L";
    const c = document.createElement("canvas");
    const ctx = c.getContext("2d");
    if (!ctx) return null;
    ctx.font = '700 120px "Exo 2", system-ui, sans-serif';
    const w = Math.ceil(ctx.measureText(text).width) + 40;
    c.width = w;
    c.height = 170;
    ctx.font = '700 120px "Exo 2", system-ui, sans-serif';
    ctx.fillStyle = "#ffffff";
    ctx.textBaseline = "middle";
    ctx.fillText(text, 20, 85);
    return c.toDataURL("image/png");
  } catch {
    return null;
  }
}

type Shape = "landscape" | "portrait";

// The pop-up's size, as shares of the window: 60% by default, dragged bigger or smaller by its corner
// and kept for next time (Chris, 16 Dec).
// What the two qualities change (flythrough.rs: Options::crf and the encoder's arguments): only the
// compression. Size, frame rate and the render's time stay the same.
function qualityHover(q: "standard" | "high", size: string): string {
  const common = `${size}, 30 fps, H.264 (x264), 8-bit 4:2:0, Rec.709 (BT.709) colour, tagged`;
  return q === "standard"
    ? `Standard: CRF 18. ${common}. Smaller files.`
    : `High: CRF 16, less compression than Standard's 18 (lower is less), so faint nebula and noise keep a little more detail. ${common}. Files about 40% bigger; same render time.`;
}

const SIZE_KEY = "rapidone.flythrough.size";
const SIZE_MIN = 0.45;
const SIZE_MAX = 0.96;
const clampSize = (v: unknown) => (typeof v === "number" && Number.isFinite(v) ? Math.min(SIZE_MAX, Math.max(SIZE_MIN, v)) : 0.6);
function keptSize(): { w: number; h: number } {
  try {
    const v = JSON.parse(localStorage.getItem(SIZE_KEY) ?? "null");
    return { w: clampSize(v?.w), h: clampSize(v?.h) };
  } catch {
    return { w: 0.6, h: 0.6 };
  }
}

const baseName = (p: string) => p.split(/[\\/]/).pop() ?? p;

export default function FlyThroughDialog({ path, layers, onClose }: { path: string; layers: LayerRender[]; onClose: () => void }) {
  const [prepared, setPrepared] = useState<FlyThroughPrepared | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [ffmpeg, setFfmpeg] = useState(true);
  // Which video gets made (one at a time: Chris, 16 Dec); the preview shows it.
  const [videos, setVideos] = useState<"landscape" | "portrait">("landscape");
  const landscape = videos === "landscape";
  const portrait = videos === "portrait";
  const [uhd, setUhd] = useState(false);
  const [style, setStyle] = useState<Style>("fly");
  const cube = style === "cube";
  const start0 = { depth: 0, push: 0, tilt: 0, zoom: 0, length: 20 };
  const [kept, setKept] = useState<Record<Style, Record<SliderId, number>>>({ fly: start0, cube: start0 });
  const values = kept[style];
  const sliders = SLIDERS[style];
  const [outline, setOutline] = useState(true);
  const [focus, setFocus] = useState<[number, number] | null>(null);
  // The fly-through zooms back out after the zoom in, still panning (Chris, 28 Dec).
  const [zoomOut, setZoomOut] = useState(false);
  const [reveal, setReveal] = useState(false);
  // Fly-through, then the cube, then the reveal, as one video (Chris, 28 Dec); each with its own sliders.
  const [all, setAll] = useState(false);
  const [quality, setQuality] = useState<"standard" | "high">("standard");
  const [t, setT] = useState(0);
  const [frames, setFrames] = useState<Partial<Record<Shape, FlyThroughFrame>>>({});
  const [done, setDone] = useState<string | null>(null);
  const [rendering, setRendering] = useState<{
    fraction: number;
    message: string;
  } | null>(null);
  const [groupOn, setGroupOn] = useState(false);
  const held = useRef<string | null>(null);
  const [heldKey, setHeldKey] = useState<string | null>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState(keptSize);
  // The pop-up's and the preview area's sizes in pixels, as they lay out: the settings scale up with a big
  // pop-up, and a portrait preview's column narrows to it, so the settings sit beside it (Chris, 16 Dec).
  const previewsRef = useRef<HTMLDivElement>(null);
  const [laid, setLaid] = useState({ bw: 0, bh: 0, ph: 0 });
  useEffect(() => {
    const box = boxRef.current;
    if (!box) return;
    const measure = () => {
      const next = { bw: box.clientWidth, bh: box.clientHeight, ph: previewsRef.current?.clientHeight ?? 0 };
      setLaid((was) => (was.bw === next.bw && was.bh === next.bh && was.ph === next.ph ? was : next));
    };
    const ro = new ResizeObserver(measure);
    ro.observe(box);
    if (previewsRef.current) ro.observe(previewsRef.current);
    measure();
    return () => ro.disconnect();
    // The box and the preview area are there from the first render (the window opens whole).
  }, []);
  // 1 at the smallest pop-up (900 × 600), up to 1.5 on a big one.
  const zoom = laid.bw ? Math.min(1.5, Math.max(1, Math.min(laid.bw / 1150, laid.bh / 650))) : 1;
  // Dragging the corner: the box stays centred, so it grows by twice the pointer's move.
  const startResize = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    const from = { x: e.clientX, y: e.clientY, ...size };
    let last = size;
    const move = (ev: PointerEvent) => {
      last = {
        w: clampSize(from.w + (2 * (ev.clientX - from.x)) / window.innerWidth),
        h: clampSize(from.h + (2 * (ev.clientY - from.y)) / window.innerHeight),
      };
      setSize(last);
    };
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
      try {
        localStorage.setItem(SIZE_KEY, JSON.stringify(last));
      } catch {
        // Not kept: the next pop-up opens at 60%.
      }
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  };

  const cubeLook = { tilt: 1 + kept.cube.tilt / 100, zoom: 1 + kept.cube.zoom / 200, outline };
  const options: FlyThroughOptions = {
    landscape,
    portrait,
    uhd,
    duration: values.length,
    depth: 1 + values.depth / 100,
    push: 1 + values.push / 100,
    focus,
    zoomOut,
    reveal,
    quality,
    cube: cube ? cubeLook : null,
    thenCube: null,
  };
  // What Render makes: the style shown, or all three.
  const renderOptions: FlyThroughOptions = !all
    ? options
    : {
        ...options,
        duration: kept.fly.length,
        depth: 1 + kept.fly.depth / 100,
        push: 1 + kept.fly.push / 100,
        reveal: true,
        cube: null,
        thenCube: { duration: kept.cube.length, depth: 1 + kept.cube.depth / 100, look: cubeLook },
      };
  const optionsKey = JSON.stringify(options);

  // The picture at full size, once (the engine keeps it while the dialog is open).
  useEffect(() => {
    let stale = false;
    flythroughFfmpeg()
      .then((ok) => !stale && setFfmpeg(ok))
      .catch(() => {});
    flythroughPrepare(path, layers)
      .then((p) => !stale && setPrepared(p))
      .catch((e) => !stale && setFailed(String(e)));
    boxRef.current?.focus();
    return () => {
      stale = true;
      // Closed: a render still running is stopped, and the full-size pictures go.
      void flythroughCancel().finally(() => void flythroughRelease());
    };
    // Opened for one picture: the layers are read once.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // The preview frames (one per video made) follow the options and the scrubber (the newest asked wins).
  // The Cube effect's take longer: one at a time, then the newest.
  const asked = useRef(0);
  const cubeBusy = useRef(false);
  const cubeNext = useRef<(() => void) | null>(null);
  const outName = `${baseName(path).replace(/\.[^.]+$/, "")}_${all ? "all3" : cube ? "cube" : "flythrough"}_${portrait ? "portrait" : "landscape"}.mp4`;
  const shapes: Shape[] = [...(landscape ? (["landscape"] as const) : []), ...(portrait ? (["portrait"] as const) : [])];
  useEffect(() => {
    if (!prepared) return;
    const n = ++asked.current;
    const show = () =>
      Promise.all(shapes.map((v) => flythroughPreview(prepared.key, v, options, t).then((f) => [v, f] as const)))
        .then((got) => n === asked.current && setFrames(Object.fromEntries(got)))
        .catch((e) => n === asked.current && setFailed(String(e)));
    const showCube = () => {
      if (n !== asked.current) return;
      if (cubeBusy.current) {
        cubeNext.current = showCube;
        return;
      }
      cubeBusy.current = true;
      void show().finally(() => {
        cubeBusy.current = false;
        const next = cubeNext.current;
        cubeNext.current = null;
        next?.();
      });
    };
    const timer = window.setTimeout(cube ? showCube : show, 60);
    return () => window.clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [prepared, t, optionsKey]);
  const soft = shapes.map((v) => frames[v]).find((f) => f?.soft);

  const set = (id: SliderId, v: number) => {
    const d = sliders.find((s) => s.id === id)!;
    setKept((k) => ({ ...k, [style]: { ...k[style], [id]: Math.min(d.max, Math.max(d.min, Math.round(v))) } }));
  };
  const pickStyle = (to: Style) => {
    if (to === style || rendering) return;
    // The other style's picture goes at once; its own takes a moment the first time.
    setFrames({});
    setDone(null);
    setStyle(to);
    // The cube starts square on, just the picture: show it turned.
    setT(to === "cube" ? 0.2 : 0);
  };

  const start = async () => {
    if (!prepared || rendering) return;
    // Where to save it: the working folder (the TIFF's) and the usual name to start with (Chris, 16 Dec).
    const sep = path.includes("\\") && !path.includes("/") ? "\\" : "/";
    const dir = path.slice(0, Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")));
    const saveTo = await save({
      title: all ? "Save the video" : cube ? "Save the Cube effect video" : "Save the fly-through video",
      defaultPath: `${dir}${sep}${outName}`,
      filters: [{ name: "MP4 video", extensions: ["mp4"] }],
    }).catch(() => null);
    if (!saveTo) return;
    setDone(null);
    setRendering({ fraction: 0, message: "Starting…" });
    const unlisten = await onFlythroughProgress((p) => setRendering(p)).catch(() => null);
    try {
      const label = renderOptions.reveal ? await labelPng() : null;
      const written = await flythroughRender(prepared.key, path, renderOptions, label, saveTo);
      // Said in the pop-up, which stays open for another render (Chris, 16 Dec).
      setRendering(null);
      setDone(`Complete: saved ${written.map(baseName).join(", ")}`);
    } catch (e) {
      const msg = String(e);
      if (msg.includes("cancelled")) {
        setRendering(null);
      } else {
        setRendering(null);
        setFailed(msg);
      }
    } finally {
      unlisten?.();
    }
  };

  // Edit's slider keys: Shift+M selects the group; a slider's letter held with ↑/↓ moves it.
  const onKeyDown = (e: React.KeyboardEvent) => {
    e.stopPropagation();
    if (e.key === "Escape") {
      if (groupOn) setGroupOn(false);
      else if (!rendering) onClose();
      return;
    }
    if (rendering) return;
    const k = e.key.toUpperCase();
    if (e.shiftKey && k === "M") {
      setGroupOn((on) => !on);
      e.preventDefault();
      return;
    }
    if (!groupOn) return;
    if (!e.ctrlKey && !e.metaKey && !e.altKey && sliders.some((s) => s.key === k)) {
      held.current = k;
      setHeldKey(k);
      e.preventDefault();
      return;
    }
    const d = sliders.find((s) => s.key === held.current);
    if (!d) return;
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      const step = e.ctrlKey || e.metaKey ? d.big : d.step;
      set(d.id, values[d.id] + (e.key === "ArrowUp" ? step : -step));
      e.preventDefault();
    } else if (e.key === "Backspace") {
      set(d.id, d.reset);
      e.preventDefault();
    }
  };
  const onKeyUp = (e: React.KeyboardEvent) => {
    e.stopPropagation();
    if (e.key.toUpperCase() === held.current) {
      held.current = null;
      setHeldKey(null);
    }
  };

  // A click on a preview: the spot of the picture under it (through the part that frame shows)
  // becomes the focus point.
  const pickFocus = (e: React.MouseEvent<HTMLImageElement>, f: FlyThroughFrame) => {
    if (rendering || cube) return;
    const r = e.currentTarget.getBoundingClientRect();
    const u = (e.clientX - r.left) / r.width;
    const v = (e.clientY - r.top) / r.height;
    const [x0, y0, x1, y1] = f.view;
    const clamp = (n: number) => Math.min(1, Math.max(0, n));
    setFocus([clamp(x0 + u * (x1 - x0)), clamp(y0 + v * (y1 - y0))]);
  };
  // Where the focus point is in a preview frame (null when that frame doesn't show it).
  const focusAt = (f: FlyThroughFrame): [number, number] | null => {
    if (!focus || cube) return null;
    const [x0, y0, x1, y1] = f.view;
    const u = (focus[0] - x0) / (x1 - x0);
    const v = (focus[1] - y0) / (y1 - y0);
    return u >= 0 && u <= 1 && v >= 0 && v <= 1 ? [u, v] : null;
  };

  return createPortal(
    <div className="starnet-dialog" role="dialog" aria-modal="true" aria-label="3D Fly-through">
      <div className="starnet-dialog__box terminal flythrough" ref={boxRef} tabIndex={-1} onKeyDown={onKeyDown} onKeyUp={onKeyUp} style={{ width: `${size.w * 100}vw`, height: `${size.h * 100}vh` }}>
        <div className="flythrough__resize" onPointerDown={startResize} title="Drag to resize (kept for next time)" aria-hidden="true" />
        <div className="terminal__line terminal__line--title">3D FLY-THROUGH // {cube ? "the edited picture as a cloud turning in a box" : "the edited picture as a parallax video"}</div>
        <button
          type="button"
          className="flythrough__close"
          onClick={() => (rendering ? void flythroughCancel() : onClose())}
          title={rendering ? "Cancel the render" : "Close (Esc)"}
          aria-label="Close"
        >
          ×
        </button>
        {failed && <p className="merge-dialog__problem">{failed}</p>}
        {!ffmpeg && <p className="merge-dialog__problem">The video encoder (ffmpeg) wasn't found, so the video can't be made.</p>}
        {/* The whole window from the start, at its final size, the preview filling in when it's ready:
            no small "preparing" box first (Chris, 16 Dec). */}
        {!failed && (
          <div className="flythrough__style" style={{ zoom }}>
            <div className="modeswitch flythrough__switch" role="tablist" aria-label="Style">
              <span className="modeswitch__slider" style={{ transform: `translateX(${cube ? 100 : 0}%)` }} aria-hidden="true" />
              {(
                [
                  ["fly", "Fly-through", "The camera pans across the picture and moves in, nearer gas and stars sliding past faster"],
                  ["cube", "Cube effect", "The nebula as a glowing cloud with its stars in a thin box, turned once all the way round"],
                ] as const
              ).map(([v, label, title]) => (
                <button
                  key={v}
                  type="button"
                  role="tab"
                  aria-selected={style === v}
                  className={`modeswitch__option${style === v ? " modeswitch__option--on" : ""}`}
                  title={title}
                  onClick={() => pickStyle(v)}
                  disabled={Boolean(rendering)}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>
        )}
        {!failed && (
          <div className="flythrough__body">
            <div className="flythrough__pictures" style={portrait && laid.ph ? { flex: `0 1 ${Math.max(Math.round(560 * zoom), Math.round((laid.ph * 9) / 16))}px` } : undefined}>
              <div className="flythrough__previews" ref={previewsRef} style={{ "--fly-zoom": zoom } as React.CSSProperties}>
                {shapes.map((v) => {
                  const f = frames[v];
                  const at = f ? focusAt(f) : null;
                  return (
                    <div key={v} className={`flythrough__preview flythrough__preview--${v}`}>
                      {/* The Video switch just above the picture, the scrubber just below, wherever it sits (Chris, 16 Dec). */}
                      <div className="flythrough__above">
                        <div className="flythrough__centred flythrough__videos" style={{ zoom }}>
                          <span className="flythrough__label">Video</span>
                          <div className="modeswitch flythrough__switch" role="tablist" aria-label="Video">
                            <span
                              className="modeswitch__slider"
                              style={{
                                transform: `translateX(${["landscape", "portrait"].indexOf(videos) * 100}%)`,
                              }}
                              aria-hidden="true"
                            />
                            {(
                              [
                                ["landscape", "Landscape", "1920×1080 (or 3840×2160 in 4K), for YouTube"],
                                ["portrait", "Portrait", "1080×1920, for TikTok, Reels and Shorts"],
                              ] as const
                            ).map(([v, label, title]) => (
                              <button
                                key={v}
                                type="button"
                                role="tab"
                                aria-selected={videos === v}
                                className={`modeswitch__option${videos === v ? " modeswitch__option--on" : ""}`}
                                title={title}
                                onClick={() => setVideos(v)}
                                disabled={Boolean(rendering)}
                              >
                                {label}
                              </button>
                            ))}
                          </div>
                        </div>
                      </div>
                      <div className="flythrough__below">
                        <div className="flythrough__scrub" style={{ zoom }}>
                          <HSlider min={0} max={1} step={0.001} value={t} onChange={setT} width={200} aria-label="Moment in the clip" title="Scrub through the clip" />
                          {[
                            ["start", 0],
                            ["middle", 0.5],
                            ["end", 1],
                          ].map(([label, v]) => (
                            <button key={label} type="button" className="terminal__alt" onClick={() => setT(v as number)}>
                              {`> ${label}`}
                            </button>
                          ))}
                        </div>
                        <div className="flythrough__hint" style={{ zoom }}>
                          {cube ? (
                            "One picture holds no real depth, so the cloud's shape is an artistic guess."
                          ) : focus ? (
                            <>
                              Focus point set.{" "}
                              <button type="button" className="terminal__alt" onClick={() => setFocus(null)} disabled={Boolean(rendering)}>
                                {"> clear"}
                              </button>
                            </>
                          ) : (
                            "Click a preview to choose a focus point (optional). Scrub to reach other parts of the picture."
                          )}
                        </div>
                      </div>
                      {f ? (
                        <img
                          src={f.image}
                          alt={`Preview of the ${v} video`}
                          className={cube ? "flythrough__plain" : undefined}
                          title={cube ? undefined : "Click to choose a focus point: the camera slows down and moves in closer as it passes it"}
                          onClick={(e) => pickFocus(e, f)}
                          draggable={false}
                        />
                      ) : (
                        <span className="flythrough__loading">{prepared ? (cube ? "Building the cloud…" : "Rendering the preview…") : "Rendering the picture and finding its stars…"}</span>
                      )}
                      {at && (
                        <span
                          className="flythrough__focus"
                          style={{
                            left: `${at[0] * 100}%`,
                            top: `${at[1] * 100}%`,
                          }}
                          aria-hidden="true"
                        />
                      )}
                    </div>
                  );
                })}
              </div>
              {soft && (
                <p className="merge-dialog__problem">The picture is enlarged up to {soft.magnification.toFixed(1)}× in this video, so it will look soft. Less Push in, or no 4K, keeps it sharper.</p>
              )}
            </div>
            <div className="flythrough__settings" style={{ zoom }}>
              {landscape && (
                <div className="flythrough__row">
                  <label className="flythrough__check" title="The landscape video at 3840×2160 (the portrait one stays 1080×1920)">
                    <input type="checkbox" checked={uhd} onChange={(e) => setUhd(e.target.checked)} disabled={Boolean(rendering)} /> Landscape in 4K
                  </label>
                </div>
              )}
              <section className={`panel__group flythrough__panel${groupOn ? " panel__group--lit" : ""}`} onClick={() => setGroupOn(true)}>
                <h3 className="panel__title" title="Motion: click, or Shift+M, selects it; then hold a slider's letter and press ↑ / ↓ (Ctrl for a big step, Backspace resets). Esc leaves">
                  <span className="panel__key">M</span>otion
                </h3>
                <div className="panel__sliders">
                  {sliders.map((d) => (
                    <VSlider
                      key={`${style}-${d.id}`}
                      def={PANEL_DEFS[style][d.id]!}
                      value={values[d.id]}
                      neutral={d.reset}
                      active={groupOn && heldKey === d.key}
                      showName
                      hint={`Shift+M, then hold ${d.key} and press ↑ / ↓ · drag, scroll or type a value · double-click resets`}
                      onChange={(v) => !rendering && set(d.id, v)}
                    />
                  ))}
                </div>
              </section>
              {!cube && (
                <div className="flythrough__row">
                  <label
                    className="flythrough__check"
                    title="The camera moves in as usual, then back out to where it began while it carries on across the picture. It's closest half way through, over the focus point if there is one"
                  >
                    <input type="checkbox" checked={zoomOut} onChange={(e) => setZoomOut(e.target.checked)} disabled={Boolean(rendering)} /> Zoom back out
                  </label>
                </div>
              )}
              {cube && (
                <div className="flythrough__row">
                  <label className="flythrough__check" title="The thin lines round the cloud. They fade out where the video starts and ends, square on">
                    <input type="checkbox" checked={outline} onChange={(e) => setOutline(e.target.checked)} disabled={Boolean(rendering)} /> Show the box
                  </label>
                </div>
              )}
              <div className="flythrough__row">
                <label className="flythrough__check" title="5 seconds at the end: a crossfade to the edited picture, still, with ORIGINAL underneath">
                  <input type="checkbox" checked={reveal || all} onChange={(e) => setReveal(e.target.checked)} disabled={Boolean(rendering) || all} /> Add "Original" reveal at the end
                </label>
              </div>
              <div className="flythrough__row">
                <label
                  className="flythrough__check"
                  title={`One video: the fly-through (${kept.fly.length} s), then the Cube effect (${kept.cube.length} s), then the Original reveal (5 s), fading from one to the next. Each uses its own sliders; the switch at the top shows them`}
                >
                  <input type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} disabled={Boolean(rendering)} /> All 3 in one video ({kept.fly.length + kept.cube.length + 5} s)
                </label>
              </div>
              <div className="flythrough__centred flythrough__quality">
                <span className="flythrough__label">Quality</span>
                <div className="modeswitch flythrough__switch" role="tablist" aria-label="Quality">
                  <span
                    className="modeswitch__slider"
                    style={{
                      transform: `translateX(${quality === "standard" ? 0 : 100}%)`,
                    }}
                    aria-hidden="true"
                  />
                  {(["standard", "high"] as const).map((q) => (
                    <button
                      key={q}
                      type="button"
                      role="tab"
                      aria-selected={quality === q}
                      className={`modeswitch__option${quality === q ? " modeswitch__option--on" : ""}`}
                      title={qualityHover(q, portrait ? "1080×1920" : uhd ? "3840×2160 (4K)" : "1920×1080")}
                      onClick={() => setQuality(q)}
                      disabled={Boolean(rendering)}
                    >
                      {q === "standard" ? "Standard" : "High"}
                    </button>
                  ))}
                </div>
              </div>
              <p className="flythrough__saved">
                Render video asks where to save it, starting in the working folder as
                <br />
                <span>{outName}</span>
              </p>
            </div>
          </div>
        )}
        {rendering && (
          <div className="flythrough__progress" style={{ zoom }} aria-live="polite">
            <div className="flythrough__bar">
              <span style={{ width: `${Math.round(rendering.fraction * 100)}%` }} />
            </div>
            <span>
              {rendering.message} {Math.round(rendering.fraction * 100)}%
            </span>
          </div>
        )}
        {done && !rendering && (
          <p className="flythrough__done" style={{ zoom }} aria-live="polite">
            {done}
          </p>
        )}
        <div className="starnet-dialog__actions" style={{ zoom }}>
          {rendering ? (
            <button type="button" className="terminal__alt" onClick={() => void flythroughCancel()}>
              {"> cancel render"}
            </button>
          ) : (
            <>
              <button type="button" className="terminal__prompt" onClick={() => void start()} disabled={!prepared || !ffmpeg}>
                {"> render video"}
              </button>
              <button type="button" className="terminal__alt" onClick={onClose}>
                {"> close"}
              </button>
            </>
          )}
        </div>
      </div>
    </div>,
    document.body,
  );
}
