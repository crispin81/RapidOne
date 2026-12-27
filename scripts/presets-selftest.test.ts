/**
 * What a preset saves and does to another photo (preset.ts), checked without the app:
 *   node --test scripts/presets-selftest.test.ts   (npm run test:presets)
 */

import test from "node:test";
import assert from "node:assert/strict";
import { registerHooks } from "node:module";

// The app's files import each other without ".ts" (Vite finds them); Node needs it.
registerHooks({
  resolve: (specifier, context, next) => next(/^\.\.?\/[^.]+$/.test(specifier) ? `${specifier}.ts` : specifier, context),
});
const { applyLightroom, parsePreset, presetFromPhoto, presetFromState, presetText } = await import("../src/preset.ts");
const { ALL_SLIDERS, defaultsFor, SLIDER_GROUPS } = await import("../src/adjustments.ts");
const { DEFAULT_CURVES } = await import("../src/curves.ts");
const { DEFAULT_GRADE } = await import("../src/grade.ts");
const { DEFAULT_MIXER } = await import("../src/mixer.ts");

type Edits = Record<string, number>;
const state = (edits: Edits) => ({ edits, profile: "shinobiColour" as const, mixer: DEFAULT_MIXER, curves: DEFAULT_CURVES, grade: DEFAULT_GRADE });
const AS_SHOT = { temperature: 5200, tint: 7 };
/** Saved to its file's text and read back, as the app does. */
const saved = (edits: Edits, path = "a.rw2") => parsePreset(presetText(presetFromPhoto("Test", state(edits), defaultsFor(path), AS_SHOT)))!;
const applied = (settings: Parameters<typeof applyLightroom>[1], edits: Edits) => applyLightroom(state(edits), settings, true).edits as Edits;
const group = (name: string) => SLIDER_GROUPS.find((g) => g.name === name)!.sliders.map((d) => d.id);
const KEYSTONE = group("Keystone");
const OWN_WAY = new Set(["temperature", "tint", ...group("People Mask"), ...KEYSTONE]);
/** Every slider away from its starting value. */
const MOVED: Edits = { ...Object.fromEntries(ALL_SLIDERS.map((d) => [d.id, d.neutral === d.max ? d.neutral - 3 : Math.min(d.max, d.neutral + 3)])), temperature: 4500 };

test("a slider never moved goes back to the other photo's own starting value", () => {
  const preset = saved({ exposure: 1 });
  for (const path of ["a.rw2", "a.jpg"]) {
    const shown: Edits = { ...defaultsFor(path), ...applied(preset.settings, MOVED) };
    for (const d of ALL_SLIDERS) {
      if (OWN_WAY.has(d.id)) continue;
      assert.equal(shown[d.id], d.id === "exposure" ? 1 : defaultsFor(path)[d.id], `${d.id} on ${path}`);
    }
  }
});

test("every moved slider is saved and applied, but Keystone", () => {
  const preset = saved(MOVED);
  assert.deepEqual(applied(preset.settings, {}), Object.fromEntries(Object.entries(MOVED).filter(([id]) => !KEYSTONE.includes(id))));
});

test("Keystone is never saved, and another photo's is left alone", () => {
  const theirs = { rotate: 2, vertical: 10, horizontal: -5, scale: 110 };
  for (const from of [{ exposure: 1 }, MOVED]) {
    const preset = saved(from);
    assert.ok(KEYSTONE.every((id) => !(id in preset.settings.sliders)));
    const after = applied(preset.settings, { ...theirs, autoTransform: 1 });
    assert.deepEqual(KEYSTONE.map((id) => after[id]), Object.values(theirs));
    assert.equal(after.autoTransform, 1);
  }
});

test("Kelvin or Tint moved alone is kept, the other as the photo had it", () => {
  const wb = (e: Edits) => [e.temperature, e.tint];
  assert.deepEqual(wb(applied(saved({ temperature: 4500 }).settings, { temperature: 3000, tint: 20 })), [4500, 7]);
  assert.deepEqual(wb(applied(saved({ tint: 12 }).settings, {})), [5200, 12]);
  assert.deepEqual(wb(applied(saved({ temperature: 4500, tint: 0 }).settings, {})), [4500, 0]);
  // Neither moved: as shot, as before.
  assert.deepEqual(wb(applied(saved({}).settings, { temperature: 3000, tint: 20 })), [undefined, undefined]);
});

test("reset by double-click (the starting value written in) is the same as never moved", () => {
  for (const path of ["a.rw2", "a.jpg"]) {
    const { temperature: _k, tint: _t, ...start } = defaultsFor(path);
    assert.deepEqual(saved({ ...start, ...AS_SHOT }, path), saved({}, path));
  }
});

test("the lens correction switch: on, off, or back to the automatic setting", () => {
  assert.equal(applied(saved({ lensCorrect: 0 }).settings, { lensCorrect: 100 }).lensCorrect, 0);
  assert.equal(applied(saved({ lensCorrect: 100 }).settings, {}).lensCorrect, 100);
  assert.equal(applied(saved({}).settings, { lensCorrect: 100 }).lensCorrect, undefined);
});

test("a preset saved before leaves what it doesn't hold alone, its lens switch included", () => {
  // presetFromState is what Save wrote before, and what a style's look still uses.
  const old = parsePreset(presetText(presetFromState("Old", state({ exposure: 1, lensCorrect: 0 }))))!;
  assert.equal(old.settings.atDefault, undefined);
  const after = applied(old.settings, { ...MOVED, lensCorrect: 100 });
  const { temperature: _k, tint: _t, ...rest } = MOVED;
  assert.deepEqual(after, { ...rest, exposure: 1, lensCorrect: 100 });
});
