/**
 * Timelapse ramp and deflicker (src/timelapse.ts).
 *   node --test scripts/timelapse-selftest.test.ts   (npm run test:timelapse)
 */
import test from "node:test";
import assert from "node:assert/strict";
import { deflickerOffsets, ease, lerpKelvin, naturalCompare, parseTimelapse, rampBetween, rampSequence, withRampValue, DEFAULT_TIMELAPSE, videoBox } from "../src/timelapse.ts";

const none = () => undefined;

test("frames sort naturally (frame_9 before frame_10)", () => {
  assert.deepEqual(["frame_10.RW2", "frame_9.RW2", "frame_100.RW2"].sort(naturalCompare), ["frame_9.RW2", "frame_10.RW2", "frame_100.RW2"]);
});

test("smoothing 0 is a straight line, 100 eases in and out", () => {
  assert.equal(ease(0.25, 0), 0.25);
  assert.ok(ease(0.25, 1) < 0.25);
  assert.ok(ease(0.75, 1) > 0.75);
  assert.equal(ease(0.5, 1), 0.5);
  assert.equal(ease(0, 1), 0);
  assert.equal(ease(1, 1), 1);
});

test("Kelvin ramps in mired: halfway between 3200 K and 6400 K is about 4267 K, not 4800 K", () => {
  assert.ok(Math.abs(lerpKelvin(3200, 6400, 0.5) - 4266.67) < 0.1);
});

test("sliders ramp; a slider on one keyframe only ramps from its neutral; transform sliders are carried", () => {
  const a = { path: "a", snap: { edits: { exposure: 1, rotate: 2, contrast: 20 } } };
  const b = { path: "b", snap: { edits: { exposure: -1, rotate: 5 } } };
  const neutral = (_f: string, id: string) => (id === "contrast" ? 0 : undefined);
  const s = rampBetween(a, b, 0.25, neutral);
  assert.equal(s.edits?.exposure, 0.5);
  assert.equal(s.edits?.contrast, 15);
  assert.equal(s.edits?.rotate, 2);
  assert.equal(rampBetween(a, b, 0.75, neutral).edits?.rotate, 5);
});

test("Kelvin left at as-shot on one keyframe uses that frame's as-shot value; unknown holds flat", () => {
  const a = { path: "a", snap: { edits: { temperature: 3000 } } };
  const b = { path: "b", snap: {} };
  assert.equal(rampBetween(a, b, 0.5, none).edits?.temperature, 3000);
  const known = rampBetween(a, b, 0.5, (f, id) => (f === "b" && id === "temperature" ? 6000 : undefined)).edits?.temperature ?? 0;
  assert.ok(Math.abs(known - 4000) < 0.01);
});

test("curves ramp point by point only when both have as many points", () => {
  const mk = (y: number) => ({ luma: [{ x: 0, y: 0 }, { x: 0.5, y }, { x: 1, y: 1 }], rgb: [], r: [], g: [], b: [] });
  const s = rampBetween({ path: "a", snap: { curves: mk(0.4) } }, { path: "b", snap: { curves: mk(0.6) } }, 0.5, none);
  assert.equal(s.curves?.luma[1].y, 0.5);
  const odd = { ...mk(0.6), luma: [{ x: 0, y: 0 }, { x: 1, y: 1 }] };
  const s2 = rampBetween({ path: "a", snap: { curves: mk(0.4) } }, { path: "b", snap: { curves: odd } }, 0.2, none);
  assert.equal(s2.curves?.luma.length, 3);
});

test("a radial mask on both keyframes moves; brush strokes come from the nearer keyframe", () => {
  const g = (x: number, kind = "radial") => ({ kind, centre: [x, 0.5], rx: 0.1, ry: 0.1, angle: 0, feather: 50, exposure: x, strokes: [{ x }] }) as never;
  const s = rampBetween({ path: "a", snap: { gradients: [g(0.2)] } }, { path: "b", snap: { gradients: [g(0.6)] } }, 0.5, none);
  const r = s.gradients?.[0] as unknown as { centre: number[]; exposure: number; strokes: { x: number }[] };
  assert.deepEqual(r.centre, [0.4, 0.5]);
  assert.equal(r.exposure, 0.4);
  assert.equal(r.strokes[0].x, 0.6);
  const t = rampBetween({ path: "a", snap: { gradients: [g(0.2)] } }, { path: "b", snap: { gradients: [g(0.6, "linear")] } }, 0.2, none);
  assert.deepEqual((t.gradients?.[0] as unknown as { centre: number[] }).centre, [0.2, 0.5]);
});

test("the sequence: keyframes untouched, ends held flat, fewer than two keyframes ramps nothing", () => {
  const frames = ["f0", "f1", "f2", "f3", "f4", "f5"];
  const snaps: Record<string, { edits: Record<string, number> }> = { f1: { edits: { exposure: 0 } }, f4: { edits: { exposure: 3 } } };
  const out = rampSequence(frames, new Set(["f1", "f4"]), (p) => snaps[p] ?? {}, 0, none);
  assert.equal(out.has("f1"), false);
  assert.equal(out.has("f4"), false);
  assert.equal(out.get("f0")?.edits?.exposure, 0);
  assert.equal(out.get("f2")?.edits?.exposure, 1);
  assert.equal(out.get("f3")?.edits?.exposure, 2);
  assert.equal(out.get("f5")?.edits?.exposure, 3);
  assert.equal(rampSequence(frames, new Set(["f1"]), (p) => snaps[p] ?? {}, 0, none).size, 0);
});

test("deflicker pulls frames onto the rolling average, capped, never on keyframes", () => {
  const b = [0, 0, 1, 0, 0, 0, 9];
  const off = deflickerOffsets(b, 3, 1, (i) => i === 0);
  assert.equal(off[0], null);
  assert.ok(Math.abs((off[2] ?? 0) - (1 / 3 - 1)) < 1e-9);
  assert.equal(off[6], -2);
  assert.ok(deflickerOffsets(b, 3, 0, () => false).every((o) => o === null));
  const out = rampSequence(["a", "b", "c"], new Set(["a", "c"]), () => ({ edits: { exposure: 1 } }), 0, none, [null, 0.5, null]);
  assert.equal(out.get("b")?.edits?.exposure, 1.5);
});

test("settings file: defaults, ranges, odd window", () => {
  assert.deepEqual(parseTimelapse(null), DEFAULT_TIMELAPSE);
  assert.deepEqual(parseTimelapse("not json"), DEFAULT_TIMELAPSE);
  const t = parseTimelapse(JSON.stringify({ format: "rapidone-timelapse", version: 1, keyframes: ["a.RW2", 3], smoothing: 300, window: 10 }));
  assert.deepEqual(t.keyframes, ["a.RW2"]);
  assert.equal(t.smoothing, 100);
  assert.equal(t.window, 11);
  assert.equal(withRampValue(t, "ramp:window", 20).window, 21);
});

test("masks track by id, as RapidTimelapse: a copied mask moves even when the list order differs", () => {
  const g = (id: string | undefined, x: number, kind = "radial") => ({ id, kind, centre: [x, 0.5], rx: 0.1, ry: 0.1, angle: 0, feather: 50, exposure: 0 }) as never;
  // Keyframe B has the same mask second, after a new one: matched by id, not place.
  const a = { path: "a", snap: { gradients: [g("milky", 0.2)] } };
  const b = { path: "b", snap: { gradients: [g("other", 0.9), g("milky", 0.6)] } };
  const s = rampBetween(a, b, 0.25, none);
  assert.deepEqual((s.gradients?.[0] as unknown as { centre: number[] }).centre, [0.3, 0.5]);
  // Nearer keyframe B (t 0.75): its list, the copied mask ramped, the new one carried.
  const s2 = rampBetween(a, b, 0.75, none);
  const l = s2.gradients as unknown as { id: string; centre: number[] }[];
  assert.equal(l.length, 2);
  assert.deepEqual(l[0].centre, [0.9, 0.5]);
  assert.deepEqual(l[1].centre, [0.5, 0.5]);
  // A mask drawn again (a new id) is not the same mask: carried, not moved.
  const s3 = rampBetween(a, { path: "b", snap: { gradients: [g("redrawn", 0.6)] } }, 0.25, none);
  assert.deepEqual((s3.gradients?.[0] as unknown as { centre: number[] }).centre, [0.2, 0.5]);
  // Old masks without ids: matched by place, as before.
  const s4 = rampBetween({ path: "a", snap: { gradients: [g(undefined, 0.2)] } }, { path: "b", snap: { gradients: [g(undefined, 0.6)] } }, 0.5, none);
  assert.deepEqual((s4.gradients?.[0] as unknown as { centre: number[] }).centre, [0.4, 0.5]);
});

test("an Add / Subtract part's shape tracks by id inside its mask", () => {
  const shape = (id: string, x: number) => ({ id, kind: "radial", centre: [x, 0.5], rx: 0.1, ry: 0.1, angle: 0, feather: 50 });
  const m = (x: number) => ({ id: "m", kind: "subject", centre: [0.5, 0.5], rx: 0, ry: 0, angle: 0, feather: 10, exposure: 0, parts: [{ subtract: true, shape: shape("p", x) }] }) as never;
  const s = rampBetween({ path: "a", snap: { gradients: [m(0.2)] } }, { path: "b", snap: { gradients: [m(0.4)] } }, 0.5, none);
  const parts = (s.gradients?.[0] as unknown as { parts: { shape: { centre: number[] } }[] }).parts;
  assert.deepEqual(parts[0].shape.centre, [0.3, 0.5]);
});

test("rotation tracks: a radial turns the short way, a linear turns about its middle", () => {
  const r = (angle: number) => ({ id: "r", kind: "radial", centre: [0.5, 0.5], rx: 0.2, ry: 0.1, angle, feather: 50, exposure: 0 }) as never;
  const ang = (a: number, b: number, t: number) => (rampBetween({ path: "a", snap: { gradients: [r(a)] } }, { path: "b", snap: { gradients: [r(b)] } }, t, none).gradients?.[0] as unknown as { angle: number }).angle;
  assert.equal(ang(10, 50, 0.5), 30);
  // 170° to -170°: 20° of turn through 180°, not 340° back through 0°.
  assert.equal(ang(170, -170, 0.5), 180);
  // An oval at 0° and at 170° differ by 10° (half a turn looks the same).
  assert.equal(ang(0, 170, 0.5), -5);
  const l = (full: number[], zero: number[]) => ({ id: "l", kind: "linear", full, zero, centre: [0, 0], rx: 0, ry: 0, angle: 0, feather: 0, exposure: 0 }) as never;
  // A horizon gradient turned 90° about its middle: halfway it's at 45°, the lines still 0.2 apart.
  const s = rampBetween({ path: "a", snap: { gradients: [l([0.5, 0.4], [0.5, 0.6])] } }, { path: "b", snap: { gradients: [l([0.6, 0.5], [0.4, 0.5])] } }, 0.5, none);
  const g = s.gradients?.[0] as unknown as { full: number[]; zero: number[] };
  assert.ok(Math.abs(Math.hypot(g.zero[0] - g.full[0], g.zero[1] - g.full[1]) - 0.2) < 1e-3);
  assert.ok(Math.abs((g.full[0] + g.zero[0]) / 2 - 0.5) < 1e-6 && Math.abs((g.full[1] + g.zero[1]) / 2 - 0.5) < 1e-6);
  assert.ok(Math.abs(Math.abs(g.zero[0] - g.full[0]) - Math.abs(g.zero[1] - g.full[1])) < 1e-3);
  // A plain move (no turn) is unchanged: ends slide.
  const m = rampBetween({ path: "a", snap: { gradients: [l([0.2, 0.4], [0.2, 0.6])] } }, { path: "b", snap: { gradients: [l([0.6, 0.4], [0.6, 0.6])] } }, 0.25, none).gradients?.[0] as unknown as { full: number[] };
  assert.deepEqual(m.full, [0.3, 0.4]);
});

test("Render's video frame: the biggest 16:9 that fits, moved by x / y, kept in timelapse.json", () => {
  // 3:2: full width, moves up and down (as timelapse_render.rs frame_box).
  const a = videoBox(6000, 4000, 0.5, 1);
  assert.equal(a.width, 1);
  assert.ok(Math.abs(a.height - 3375 / 4000) < 1e-9);
  assert.ok(Math.abs(a.top - 625 / 4000) < 1e-9);
  // Wider than 16:9: full height, moves sideways.
  const b = videoBox(4000, 1000, 1, 0.5);
  assert.equal(b.height, 1);
  assert.ok(Math.abs(b.left + b.width - 1) < 1e-9);
  // Exactly 16:9: no room.
  assert.deepEqual(videoBox(1920, 1080, 0.2, 0.9), { left: 0, top: 0, width: 1, height: 1 });
  const f = parseTimelapse(JSON.stringify({ ...DEFAULT_TIMELAPSE, video: { uhd: true, x: 2, y: 0.25 } }));
  assert.deepEqual(f.video, { uhd: true, portrait: false, x: 1, y: 0.25, fps: 30, colour: "rec709", quality: "standard" });
  // Portrait (Chris, 16 Dec): the biggest 9:16, full height on a 3:2 picture, moving sideways.
  const p = videoBox(6000, 4000, 1, 0.5, true);
  assert.ok(Math.abs(p.width - 2250 / 6000) < 1e-9 && p.height === 1 && Math.abs(p.left - (1 - 2250 / 6000)) < 1e-9 && p.top === 0);
  assert.equal(parseTimelapse(JSON.stringify({ ...DEFAULT_TIMELAPSE, video: { portrait: true } })).video?.portrait, true);
  assert.equal(parseTimelapse(JSON.stringify({ ...DEFAULT_TIMELAPSE, video: { fps: 25 } })).video?.fps, 25);
  assert.equal(parseTimelapse(JSON.stringify({ ...DEFAULT_TIMELAPSE, video: { fps: 23 } })).video?.fps, 30);
  assert.equal(parseTimelapse(JSON.stringify(DEFAULT_TIMELAPSE)).video, undefined);
});
