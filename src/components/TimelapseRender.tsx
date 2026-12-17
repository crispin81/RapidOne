import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { createPortal } from "react-dom";
import { Clapperboard } from "lucide-react";
import { FRAME_RATES, videoBox, type VideoSettings } from "../timelapse";

/** A render under way: frames in the video so far, of how many; or its end. */
export type RenderState =
  | { kind: "idle" }
  | { kind: "rendering"; done: number; total: number; cancelling: boolean }
  | { kind: "done"; file: string }
  | { kind: "failed"; message: string };

interface FrameProps {
  /** The photo as shown (the viewer's picture, its crop included). */
  image: HTMLImageElement | null;
  video: VideoSettings;
  onVideo: (change: Partial<VideoSettings>) => void;
  /** Rendering: the frame stays where it is. */
  locked: boolean;
}

type Box = { l: number; t: number; w: number; h: number };
const sameBox = (a: Box | null, b: Box) => a !== null && a.l === b.l && a.t === b.t && a.w === b.w && a.h === b.h;

/**
 * Render's video frame on the picture (Chris, 16 Dec): the biggest 16:9 (9:16 portrait) that fits, the rest dimmed,
 * dragged to choose what the video keeps (the same place for every frame). Over the photo, put on the
 * page's body as the pickers are (PickOverlay), its box following the photo's every frame.
 */
export function VideoFrameOverlay({ image, video, onVideo, locked }: FrameProps) {
  const [box, setBox] = useState<Box | null>(null);
  const [host, setHost] = useState<Box | null>(null);
  useEffect(() => {
    let raf = 0;
    const tick = () => {
      const r = image?.getBoundingClientRect();
      const m = image?.closest(".viewer__main")?.getBoundingClientRect();
      if (r && r.width > 0 && r.height > 0) {
        const b = { l: r.left, t: r.top, w: r.width, h: r.height };
        setBox((p) => (sameBox(p, b) ? p : b));
      } else setBox(null);
      if (m) {
        const b = { l: m.left, t: m.top, w: m.width, h: m.height };
        setHost((p) => (sameBox(p, b) ? p : b));
      }
      raf = requestAnimationFrame(tick);
    };
    tick();
    return () => cancelAnimationFrame(raf);
  }, [image]);
  // The frame on the photo, in screen pixels.
  const natural = image && image.naturalWidth > 0 ? { w: image.naturalWidth, h: image.naturalHeight } : box ? { w: box.w, h: box.h } : null;
  const frac = natural ? videoBox(natural.w, natural.h, video.x, video.y, video.portrait) : null;
  const frame = box && frac ? { l: box.l + frac.left * box.w, t: box.t + frac.top * box.h, w: frac.width * box.w, h: frac.height * box.h } : null;
  const roomX = box && frac ? (1 - frac.width) * box.w : 0;
  const roomY = box && frac ? (1 - frac.height) * box.h : 0;

  const drag = useRef<{ x: number; y: number; vx: number; vy: number } | null>(null);
  const onDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (e.button !== 0 || locked) return;
    e.preventDefault();
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { x: e.clientX, y: e.clientY, vx: video.x, vy: video.y };
  };
  const onMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d) return;
    const clamp = (v: number) => Math.min(1, Math.max(0, v));
    onVideo({
      x: roomX > 0.5 ? clamp(d.vx + (e.clientX - d.x) / roomX) : 0.5,
      y: roomY > 0.5 ? clamp(d.vy + (e.clientY - d.y) / roomY) : 0.5,
    });
  };
  const onUp = () => {
    drag.current = null;
  };

  if (!box || !frame || !host) return null;
  return createPortal(
    <>
        <div
          className="tl-render__clip"
          style={{ left: host.l, top: host.t, width: host.w, height: host.h }}
          aria-hidden="true"
        >
          {/* Dimmed outside the frame: four bands round it. */}
          <div className="tl-render__dim" style={{ left: box.l - host.l, top: box.t - host.t, width: box.w, height: frame.t - box.t }} />
          <div className="tl-render__dim" style={{ left: box.l - host.l, top: frame.t + frame.h - host.t, width: box.w, height: box.t + box.h - (frame.t + frame.h) }} />
          <div className="tl-render__dim" style={{ left: box.l - host.l, top: frame.t - host.t, width: frame.l - box.l, height: frame.h }} />
          <div className="tl-render__dim" style={{ left: frame.l + frame.w - host.l, top: frame.t - host.t, width: box.l + box.w - (frame.l + frame.w), height: frame.h }} />
          <div
            className={`tl-render__frame${locked ? "" : " tl-render__frame--drag"}`}
            style={{ left: frame.l - host.l, top: frame.t - host.t, width: frame.w, height: frame.h }}
            onPointerDown={onDown}
            onPointerMove={onMove}
            onPointerUp={onUp}
            onPointerCancel={onUp}
            title={roomX > 0.5 || roomY > 0.5 ? "Drag to choose what the video keeps" : `The picture is already ${video.portrait ? "9:16" : "16:9"}: the video keeps all of it`}
          >
            <span className="tl-render__tag">{video.portrait ? "9:16" : "16:9"} · {video.uhd ? "4K" : "1080p"}</span>
          </div>
        </div>
    </>,
    document.body,
  );
}

// What the two qualities change (timelapse_render.rs `crf`, the fly-through's encoder): only the
// compression. Size, frame rate and the render's time stay the same (as the fly-through's hover says).
function qualityHover(q: "standard" | "high", size: string, fps: number): string {
  const common = `${size}, ${fps} fps, H.264 (x264), 8-bit 4:2:0, Rec.709 (BT.709) colour, tagged`;
  return q === "standard"
    ? `Standard: CRF 18. ${common}. Smaller files.`
    : `High: CRF 16, less compression than Standard's 18 (lower is less), so fine detail and noise keep a little more. ${common}. Bigger files (about 40% on a fly-through test clip); same render time.`;
}

interface PanelProps {
  frames: number;
  /** The keyframes changed since the last Prepare: the frames between them aren't blended yet. */
  stale: boolean;
  video: VideoSettings;
  onVideo: (change: Partial<VideoSettings>) => void;
  ffmpeg: boolean;
  state: RenderState;
  onRender: () => void;
  onCancel: () => void;
  onClose: () => void;
}

/**
 * Render (Chris, 16 Dec): the Render button's panel, in the picture's top right corner, not over the
 * frame's middle. Landscape 16:9 | Portrait 9:16, 1080p | 4K; while it's open the picture shows the video frame
 * (VideoFrameOverlay).
 */
export default function RenderPanel({ frames, stale, video, onVideo, ffmpeg, state, onRender, onCancel, onClose }: PanelProps) {
  const rendering = state.kind === "rendering";
  // Esc closes the panel (not while rendering: Cancel does that).
  const live = useRef({ rendering, onClose });
  live.current = { rendering, onClose };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      if (!live.current.rendering) live.current.onClose();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  const [host, setHost] = useState<Box | null>(null);
  useEffect(() => {
    let raf = 0;
    const tick = () => {
      const m = document.querySelector(".viewer__main")?.getBoundingClientRect();
      if (m) {
        const b = { l: m.left, t: m.top, w: m.width, h: m.height };
        setHost((p) => (sameBox(p, b) ? p : b));
      }
      raf = requestAnimationFrame(tick);
    };
    tick();
    return () => cancelAnimationFrame(raf);
  }, []);
  const sizeName = video.portrait ? (video.uhd ? "2160×3840 (4K) portrait" : "1080×1920 portrait") : video.uhd ? "3840×2160 (4K)" : "1920×1080";
  const panelStyle = host ? { top: host.t + 12, right: Math.max(12, window.innerWidth - (host.l + host.w) + 12) } : { top: 80, right: 12 };
  const fraction = state.kind === "rendering" && state.total > 0 ? state.done / state.total : 0;

  return createPortal(
    <>
      {/* While rendering, nothing else is clicked (the frames' edits are being read). */}
      {rendering && <div className="tl-render__block" aria-hidden="true" />}
      <div className="tl-render terminal" style={panelStyle} role="dialog" aria-label="Render" onKeyDown={(e) => e.stopPropagation()}>
        <div className="terminal__line terminal__line--title">
          <Clapperboard size={15} /> RENDER
        </div>
        {/* A × in the corner, as the fly-through's pop-up (Chris, 16 Dec), not a big close button. */}
        <button
          type="button"
          className="flythrough__close"
          onClick={() => (rendering ? onCancel() : onClose())}
          title={rendering ? "Cancel the render" : "Close (Esc)"}
          aria-label="Close"
          disabled={state.kind === "rendering" && state.cancelling}
        >
          ×
        </button>
        <div className="flythrough__row">
          <span className="flythrough__label">Video</span>
          <div className="modeswitch flythrough__switch" role="tablist" aria-label="Video shape">
            <span className="modeswitch__slider" style={{ transform: `translateX(${video.portrait ? 100 : 0}%)` }} aria-hidden="true" />
            {(
              [
                [false, "Landscape", "16:9, for YouTube and TVs"],
                [true, "Portrait", "9:16, for TikTok, Reels and Shorts"],
              ] as const
            ).map(([portrait, label, title]) => (
              <button
                key={label}
                type="button"
                role="tab"
                aria-selected={video.portrait === portrait}
                className={`modeswitch__option${video.portrait === portrait ? " modeswitch__option--on" : ""}`}
                title={title}
                onClick={() => onVideo({ portrait })}
                disabled={rendering}
              >
                {label}
              </button>
            ))}
          </div>
        </div>
        <div className="flythrough__row">
          <span className="flythrough__label">Size</span>
          <div className="modeswitch flythrough__switch" role="tablist" aria-label="Video size">
            <span className="modeswitch__slider" style={{ transform: `translateX(${video.uhd ? 100 : 0}%)` }} aria-hidden="true" />
            {(
              [
                [false, "1080p", video.portrait ? "1080×1920, 9:16" : "1920×1080, 16:9"],
                [true, "4K", video.portrait ? "2160×3840 (4K UHD), 9:16" : "3840×2160 (4K UHD), 16:9"],
              ] as const
            ).map(([uhd, label, title]) => (
              <button
                key={label}
                type="button"
                role="tab"
                aria-selected={video.uhd === uhd}
                className={`modeswitch__option${video.uhd === uhd ? " modeswitch__option--on" : ""}`}
                title={title}
                onClick={() => onVideo({ uhd })}
                disabled={rendering}
              >
                {label}
              </button>
            ))}
          </div>
        </div>
        <div className="flythrough__row">
          <span className="flythrough__label">Frame rate</span>
          <div className="modeswitch flythrough__switch tl-render__fps" role="tablist" aria-label="Frame rate">
            <span className="modeswitch__slider" style={{ transform: `translateX(${Math.max(0, FRAME_RATES.indexOf(video.fps as (typeof FRAME_RATES)[number])) * 100}%)` }} aria-hidden="true" />
            {FRAME_RATES.map((fps) => (
              <button
                key={fps}
                type="button"
                role="tab"
                aria-selected={video.fps === fps}
                className={`modeswitch__option${video.fps === fps ? " modeswitch__option--on" : ""}`}
                title={`${fps} frames a second: ${(frames / fps).toFixed(1)} s from ${frames} frames`}
                onClick={() => onVideo({ fps })}
                disabled={rendering}
              >
                {fps}
              </button>
            ))}
          </div>
        </div>
        <div className="flythrough__row">
          <span className="flythrough__label">Quality</span>
          <div className="modeswitch flythrough__switch" role="tablist" aria-label="Quality">
            <span className="modeswitch__slider" style={{ transform: `translateX(${video.quality === "high" ? 100 : 0}%)` }} aria-hidden="true" />
            {(["standard", "high"] as const).map((q) => (
              <button
                key={q}
                type="button"
                role="tab"
                aria-selected={video.quality === q}
                className={`modeswitch__option${video.quality === q ? " modeswitch__option--on" : ""}`}
                title={qualityHover(q, sizeName, video.fps)}
                onClick={() => onVideo({ quality: q })}
                disabled={rendering}
              >
                {q === "standard" ? "Standard" : "High"}
              </button>
            ))}
          </div>
        </div>
        <div className="flythrough__row">
          <span className="flythrough__label">Colour</span>
          <div className="modeswitch flythrough__switch tl-render__colour" role="tablist" aria-label="Colour mode">
            <span className="modeswitch__slider" aria-hidden="true" />
            <button
              type="button"
              role="tab"
              aria-selected
              className="modeswitch__option modeswitch__option--on"
              title="Rec.709: the standard for HD and 4K video (YouTube, TVs, phones). Same colours (primaries and white) as sRGB. More colour modes later."
            >
              Rec.709
            </button>
          </div>
        </div>
        <p className="tl-render__note">
          {frames} frames, {sizeName}, {video.fps} frames a second ({(frames / video.fps).toFixed(1)} s). Drag the frame on the picture to choose what
          the video keeps.
        </p>
        {stale && state.kind !== "rendering" && (
          <p className="merge-dialog__problem">The keyframes changed since Prepare: press Prepare first, or the frames between them go as they are now.</p>
        )}
        {!ffmpeg && <p className="merge-dialog__problem">The video encoder (ffmpeg) wasn't found, so the video can't be made.</p>}
        {state.kind === "failed" && <p className="merge-dialog__problem">{state.message}</p>}
        {state.kind === "rendering" && (
          <div className="flythrough__progress" aria-live="polite">
            <div className="flythrough__bar">
              <span style={{ width: `${Math.round(fraction * 100)}%` }} />
            </div>
            <span>
              {state.cancelling ? "Stopping…" : `Frame ${state.done} of ${state.total}`}
            </span>
          </div>
        )}
        {state.kind === "done" && (
          <p className="flythrough__done" aria-live="polite">
            Complete: {state.file}
          </p>
        )}
        <div className="starnet-dialog__actions">
          {rendering ? (
            <button type="button" className="terminal__alt" onClick={onCancel} disabled={state.kind === "rendering" && state.cancelling}>
              {"> cancel render"}
            </button>
          ) : (
            <button type="button" className="terminal__prompt" onClick={onRender} disabled={!ffmpeg || frames < 2}>
              {"> render video"}
            </button>
          )}
        </div>
      </div>
    </>,
    document.body,
  );
}
