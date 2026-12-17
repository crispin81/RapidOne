import { useEffect, useLayoutEffect, useRef, useState } from "react";
import GridScene from "./GridScene";
import type { StackProgress } from "../stack";

/**
 * The stacking view (Chris, 30 Nov: "use the home tunnel but animate the same way AstroWizard does").
 * Our own take on StackingWizard's live view, on RapidOne's home tunnel (GridScene):
 * - the tunnel's picture is the stack so far, deepening as frames are added (lined up and averaged on
 *   the Rust side, `LiveStack`), with a gold outline flashing where each frame landed on it;
 * - the current frame sits on the left, its stars that matched the reference flashing as gold
 *   constellations; a frame seiza turns away shows in red with the reason.
 * The tunnel's lines stay neutral D65 white, as everywhere (Chris, 26 Nov). A preview only: seiza's
 * result replaces it when done. Slow and gentle (Chris, 30 Nov: "not this", of a fast version): one
 * frame every few seconds whatever seiza's pace; its alignment lines draw slowly from its stars across
 * to their places on the stack, then the stack takes the newest preview.
 */

/** A 1×1 black picture: the tunnel's picture before the first frame arrives (not Storr). */
const BLANK = "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";

interface Shown {
  n: number;
  p: StackProgress;
}

/** Lines between neighbouring stars (each to its two nearest), the brightest 14: a constellation. */
function constellation(stars: [number, number][], aspect: number): [number, number, number, number][] {
  const pts = stars.slice(0, 14).map(([x, y]) => [x * aspect, y] as const);
  const seen = new Set<string>();
  const out: [number, number, number, number][] = [];
  pts.forEach(([x, y], i) => {
    const near = pts
      .map(([u, v], j) => ({ j, d: Math.hypot(u - x, v - y) }))
      .filter((o) => o.j !== i)
      .sort((a, b) => a.d - b.d)
      .slice(0, 2);
    for (const { j, d } of near) {
      if (d > 0.22) continue;
      const key = i < j ? `${i}-${j}` : `${j}-${i}`;
      if (seen.has(key)) continue;
      seen.add(key);
      out.push([x, y, pts[j][0], pts[j][1]]);
    }
  });
  return out;
}

/** How long each frame stays on screen: slow and gentle (Chris, 30 Nov), whatever seiza's pace. */
const STEP_MS = 2560; // 20% quicker than the first gentle version (Chris, 30 Nov)
/** The frame's swing into the end of the tunnel: it shows on the left, its triangles draw, then it
 * drops onto the stack, turning into line (exaggerated, so the alignment reads), and lands. */
const FLY_MS = 1840;

type Rect = { x: number; y: number; w: number; h: number };

/**
 * `refining`: seiza's last passes over all the frames (rejecting trails and hot pixels), which report
 * no frames: earlier frames keep landing until it's done, and the label says it's refining.
 */
export default function StackTunnel({
  queue,
  refining,
  onShow,
  waiting,
}: {
  queue: React.MutableRefObject<StackProgress[]>;
  refining?: string | null;
  /** Before the first frame: how far the frames have been read ("reading frames 136 / 520 …"). */
  waiting?: string | null;
  /** Each frame as it starts its swing in (replays too): the readout types its line (Chris, 30 Nov). */
  onShow?: (p: StackProgress) => void;
}) {
  const onShowRef = useRef(onShow);
  onShowRef.current = onShow;
  const [frame, setFrame] = useState<Shown | null>(null);
  const [stack, setStack] = useState<string | null>(null);
  const [aspect, setAspect] = useState(9 / 16);
  const [geo, setGeo] = useState<{ box: Rect; pic: Rect } | null>(null);
  const count = useRef(0);
  const box = useRef<HTMLDivElement>(null);
  const fly = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let timer = 0;
    let landTimer = 0;
    // Frames already in, to keep the animation going until the stack is done: seiza's refining passes
    // report no frames, so the view carries on landing earlier frames (Chris, 30 Nov: "keep the
    // animation until completion even when it's refining"). Kept to 240, thinned evenly.
    const seen: StackProgress[] = [];
    let replay = 0;
    const step = () => {
      // Only one frame every few seconds: take the newest waiting (a turned-away one first, so those
      // are seen), and the newest stack preview among all that arrived meanwhile.
      const batch = queue.current.splice(0).filter((q) => q.thumb);
      for (const q of batch) if (q.kind !== "rejected" && q.landed) seen.push(q);
      while (seen.length > 240) seen.splice(1 + Math.floor(Math.random() * (seen.length - 1)), 1);
      // Left-out frames each get their own turn (they come together at the end): the first now, the
      // rest back in the queue for the next steps.
      const rejected = batch.filter((q) => q.kind === "rejected");
      if (rejected.length > 1) queue.current.unshift(...rejected.slice(1));
      let next = rejected[0] ?? batch[batch.length - 1];
      const latestStack = [...batch].reverse().find((q) => q.stack)?.stack;
      // Nothing new: replay one already in (the stack in the tunnel stays as it is).
      if (!next && seen.length > 1) next = seen[(replay = (replay + 7) % seen.length)];
      if (next) {
        count.current += 1;
        setFrame({ n: count.current, p: next });
        onShowRef.current?.(next);
        // The stack takes it just before it lands, hidden under the frame, so there's one soft change
        // as the frame melts away, not a flash as the picture swaps and another as the frame goes.
        landTimer = window.setTimeout(() => {
          if (latestStack) setStack(latestStack);
        }, FLY_MS * 0.8);
      }
      timer = window.setTimeout(step, next ? STEP_MS : 200);
    };
    timer = window.setTimeout(step, 50);
    return () => {
      window.clearTimeout(timer);
      window.clearTimeout(landTimer);
    };
  }, [queue]);

  // Where the tunnel's picture is (the frames land on it).
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const measure = () => {
      const o = el.getBoundingClientRect();
      const n = el.querySelector(".scene__picture");
      if (!n) return;
      const b = n.getBoundingClientRect();
      setGeo({ box: { x: 0, y: 0, w: o.width, h: o.height }, pic: { x: b.left - o.left, y: b.top - o.top, w: b.width, h: b.height } });
    };
    measure();
    const t = window.setTimeout(measure, 300);
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    // The picture takes its shape from the first frame once that's decoded: measure again then.
    const pic = el.querySelector(".scene__picture");
    if (pic) ro.observe(pic);
    return () => {
      window.clearTimeout(t);
      ro.disconnect();
    };
  }, [stack, frame?.n === 1]);

  const p = frame?.p;
  const rejected = p?.kind === "rejected";
  const stars = (p?.matched ?? []) as [number, number][];
  const lines = p && !rejected ? constellation(stars, aspect) : [];
  // Where this frame lands, in screen pixels: its corners on the tunnel's picture. A frame that wasn't
  // lined up (turned away) heads for the picture's middle and drops through the floor instead.
  const c = (p?.landed ?? null) as [number, number][] | null;
  // Fixed once per frame: the picture's box can shift a pixel as a new stack goes up, and a frame
  // moving mid-flight read as a second flash.
  const landRef = useRef<{ n: number; v: { cx: number; cy: number; w: number; h: number; ang: number } | null }>({ n: -1, v: null });
  const landNow = (() => {
    if (!geo) return null;
    // Until the tunnel's picture has the frames' shape (the first frame's still decoding, the
    // picture square), a landing place would stretch the frame: wait (Chris, 30 Nov).
    if (Math.abs(geo.pic.w / geo.pic.h - aspect) > aspect * 0.04) return null;
    const { pic } = geo;
    if (!c) {
      const w = pic.w * 0.8;
      return { cx: pic.x + pic.w / 2, cy: pic.y + pic.h / 2, w, h: w / aspect, ang: 0 };
    }
    const P = c.map(([x, y]) => [pic.x + x * pic.w, pic.y + y * pic.h]);
    const w = Math.hypot(P[1][0] - P[0][0], P[1][1] - P[0][1]);
    const h = Math.hypot(P[3][0] - P[0][0], P[3][1] - P[0][1]);
    const ang = (Math.atan2(P[1][1] - P[0][1], P[1][0] - P[0][0]) * 180) / Math.PI;
    return { cx: (P[0][0] + P[2][0]) / 2, cy: (P[0][1] + P[2][1]) / 2, w, h, ang };
  })();
  if (frame && landNow && landRef.current.n !== frame.n) landRef.current = { n: frame.n, v: landNow };
  const land = frame && landRef.current.n === frame.n ? landRef.current.v : landNow;

  // The swing: from the left of the tunnel, turned well off (alternating sides), into its place.
  useLayoutEffect(() => {
    const el = fly.current;
    if (!el || !land || !geo || !frame) return;
    const cardW = Math.max(110, geo.box.w * 0.15);
    const sx = geo.box.w * 0.03 + cardW / 2 - land.cx;
    const sy = geo.box.h / 2 - land.cy;
    const s0 = cardW / land.w;
    const off = frame.n % 2 ? 11 : -9;
    const reduce = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    if (reduce) return;
    const end = rejected
      ? [
          { transform: `translate(0px, 0px) scale(0.9) rotate(${off / 2}deg)`, opacity: 1, offset: 0.75 },
          { transform: `translate(0px, ${geo.box.h * 0.6}px) scale(0.7) rotate(${off}deg)`, opacity: 0 },
        ]
      : [
          { transform: `translate(0px, 0px) scale(1) rotate(${land.ang - off * 0.15}deg)`, opacity: 1, offset: 0.86 },
          { transform: `translate(0px, 0px) scale(1) rotate(${land.ang + off * 0.05}deg)`, opacity: 1, offset: 0.94 },
          { transform: `translate(0px, 0px) scale(1) rotate(${land.ang}deg)`, opacity: 1 },
        ];
    const a = el.animate(
      [
        { transform: `translate(${sx}px, ${sy}px) scale(${s0}) rotate(${land.ang + off}deg)`, opacity: 0 },
        { transform: `translate(${sx}px, ${sy}px) scale(${s0}) rotate(${land.ang + off}deg)`, opacity: 1, offset: 0.1 },
        { transform: `translate(${sx}px, ${sy}px) scale(${s0}) rotate(${land.ang + off}deg)`, opacity: 1, offset: 0.35 },
        ...end,
      ],
      { duration: FLY_MS, easing: "ease-in-out", fill: "forwards" },
    );
    // Landed: it melts into the stack.
    let b: Animation | null = null;
    a.onfinish = () => {
      if (!rejected) b = el.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 700, easing: "ease-in-out", fill: "forwards" });
    };
    return () => {
      a.cancel();
      b?.cancel();
    };
    // Once per frame (its landing place is fixed when it arrives).
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [frame?.n, geo !== null]);

  return (
    <div className="stack-view" ref={box} aria-label="Stacking: each frame's stars are matched, and it turns into line on the stack at the end of the tunnel">
      <GridScene image={stack ?? p?.thumb ?? BLANK}>
        {!frame && (
          <div className="stack-view__wait">
            {/* The count ("136 / 520") in gold, the words as they were (Chris, 8 Dec). One span round it all. */}
            <span>
              {(waiting ?? "reading the frames…").split(/(\d+ \/ \d+)/).map((part, i) =>
                /^\d+ \/ \d+$/.test(part) ? (
                  <span key={i} className="stack-view__count">
                    {part}
                  </span>
                ) : (
                  part
                ),
              )}
            </span>
          </div>
        )}
        {frame && <div className="stack-view__tag">{refining ? `live preview · ${refining}` : "live preview · quick stretch, not the final stack"}</div>}
      </GridScene>
      {p?.thumb && land && (
        <div
          key={frame?.n}
          ref={fly}
          className={`stack-view__fly${rejected ? " stack-view__fly--rejected" : ""}`}
          style={{ left: land.cx - land.w / 2, top: land.cy - land.h / 2, width: land.w, height: land.h, transform: `rotate(${land.ang}deg)` }}
        >
          <img
            src={p.thumb}
            alt=""
            draggable={false}
            onLoad={(e) => {
              const im = e.currentTarget;
              if (im.naturalWidth && im.naturalHeight) setAspect(im.naturalWidth / im.naturalHeight);
            }}
          />
          {!rejected && stars.length > 0 && (
            <svg className="stack-view__stars" viewBox={`0 0 ${aspect} 1`} preserveAspectRatio="none" aria-hidden="true">
              {lines.map(([x1, y1, x2, y2], i) => (
                <line key={`l${i}`} x1={x1} y1={y1} x2={x2} y2={y2} pathLength={1} style={{ animationDelay: `${i * 40}ms` }} vectorEffect="non-scaling-stroke" />
              ))}
              {stars.slice(0, 14).map(([x, y], i) => (
                <circle key={`s${i}`} cx={x * aspect} cy={y} r={0.012} />
              ))}
            </svg>
          )}
        </div>
      )}
    </div>
  );
}
