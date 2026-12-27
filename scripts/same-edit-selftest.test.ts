// A kept picture is still a photo's when its edit is the same, however it was written down (sameEdit.ts).
// Run: npm run test:same-edit
import assert from "node:assert/strict";
import { test } from "node:test";
import { sameEdit } from "../src/sameEdit.ts";

const app = { exposure: 0.5, crop: { quarter: 0, angle: 5.4, x0: 0.04477634169783484, y0: 0.15154323017060387, x1: 0.53, y1: 0.66 }, gradients: [{ kind: "subject", exposure: 0.4, frozen: "abc" }, { kind: "linear", exposure: -1 }] };
/** As `sidecar::write_edit` leaves it: A to Z, and y0's last digit changed. */
const file = { exposure: 0.5, crop: { angle: 5.4, quarter: 0, x0: 0.04477634169783484, x1: 0.53, y0: 0.1515432301706039, y1: 0.66 }, gradients: [{ exposure: 0.4, frozen: "abc", kind: "subject" }, { exposure: -1, kind: "linear" }] };
const same = (a: unknown, b: unknown) => sameEdit(JSON.stringify(a), JSON.stringify(b)) && sameEdit(JSON.stringify(b), JSON.stringify(a));

test("the same edit from the file and from the app", () => {
  assert.notEqual(JSON.stringify(app), JSON.stringify(file));
  assert.ok(same(app, app) && same(app, file));
});

test("any real change is another edit", () => {
  assert.ok(!same(app, { ...file, exposure: 0.51 }));
  assert.ok(!same(app, { ...file, crop: { ...file.crop, x0: file.crop.x0 + 0.00001 } }));
  assert.ok(!same(app, { ...file, crop: { ...file.crop, angle: 5.5 } }));
  assert.ok(!same(app, { ...file, gradients: [...file.gradients].reverse() }), "masks in another order");
  assert.ok(!same(app, { ...file, gradients: file.gradients.slice(1) }), "a mask fewer");
  assert.ok(!same(app, { ...file, gradients: [{ ...file.gradients[0], frozen: "abd" }, file.gradients[1]] }), "another mask shape");
  assert.ok(!same(app, { ...file, temperature: 5200 }), "a setting only one has");
  assert.ok(!same({ a: null }, { a: 0 }) && !same({ a: {} }, { a: [] }) && !same({ a: 1 }, { a: "1" }));
});

test("nothing kept, or a viewer's key with its depth count, only matches itself", () => {
  assert.ok(!sameEdit(undefined, "{}") && !sameEdit(undefined, undefined));
  assert.ok(sameEdit('{"a":1}|depth1', '{"a":1}|depth1') && !sameEdit('{"a":1}|depth1', '{"a":1}|depth2') && !sameEdit('{"a":1}|depth1', '{"a":1}'));
});
