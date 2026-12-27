/**
 * Library stacks (src/photoStacks.ts): Retouch's hand-backs and Upscale's results join their original.
 *   node --test scripts/photostacks-selftest.test.ts   (npm run test:stacks)
 */
import test from "node:test";
import assert from "node:assert/strict";
import { buildStacks, stackTime } from "../src/photoStacks.ts";

const photo = (path: string) => ({ path, fileName: path.split("/").pop()!, timestampMs: 0, thumbBase64: "", rating: 0, pick: false });

test("an upscaled DNG, TIFF or JPEG stacks on its original, newest on top", () => {
  const s = buildStacks(["/f/a.NEF", "/f/a_upscaled-2x.dng", "/f/b.tif", "/f/b_upscaled-1.5x.tif", "/f/b_upscaled-2x-2.tif", "/f/c.JPG", "/f/c_upscaled-2x.JPG"].map(photo));
  assert.deepEqual(s.get("/f/a.NEF")?.members, ["/f/a.NEF", "/f/a_upscaled-2x.dng"]);
  assert.equal(s.get("/f/a_upscaled-2x.dng")?.parent, "/f/a.NEF");
  assert.deepEqual(s.get("/f/b.tif")?.members, ["/f/b.tif", "/f/b_upscaled-1.5x.tif", "/f/b_upscaled-2x-2.tif"]);
  assert.equal(s.get("/f/c.JPG")?.top, "/f/c_upscaled-2x.JPG");
});

test("retouched and upscaled files share one stack; one made from the other comes after it", () => {
  const s = buildStacks(["/f/a.RW2", "/f/a_retouched.tif", "/f/a_upscaled-2x.dng", "/f/a_upscaled-2x_retouched.tif", "/f/a_retouched_upscaled-2x.tif"].map(photo));
  const m = s.get("/f/a.RW2")?.members;
  assert.equal(m?.[0], "/f/a.RW2");
  assert.equal(m?.length, 5);
  assert.ok(m!.indexOf("/f/a_upscaled-2x.dng") < m!.indexOf("/f/a_upscaled-2x_retouched.tif"));
  assert.ok(m!.indexOf("/f/a_retouched.tif") < m!.indexOf("/f/a_retouched_upscaled-2x.tif"));
});

test("retouched stacks are as before, and lone made names stay on their own", () => {
  const s = buildStacks(["/f/x.CR3", "/f/x_retouched.tif", "/f/x_retouched-2.tif", "/f/y_upscaled-2x.dng", "/f/z_retouched.dng"].map(photo));
  assert.deepEqual(s.get("/f/x.CR3")?.members, ["/f/x.CR3", "/f/x_retouched.tif", "/f/x_retouched-2.tif"]);
  assert.equal(s.has("/f/y_upscaled-2x.dng"), false);
  // A RAW named _retouched is an original (Retouch only hands back TIFF / JPEG).
  assert.equal(s.has("/f/z_retouched.dng"), false);
  // "_upscaled-3x" isn't Upscale's.
  assert.equal(buildStacks(["/f/q.NEF", "/f/q_upscaled-3x.dng"].map(photo)).size, 0);
});

test("a retouched TIFF without a capture time counts as taken when its original was", () => {
  const at = (path: string, timestampMs: number) => ({ ...photo(path), timestampMs });
  // As in a 422-photo export (24 Dec): the TIFFs (time 0) went first, before every RAW.
  const list = [at("/f/P1368605_retouched.tif", 0), at("/f/P1368569.RW2", 100), at("/f/P1368605.RW2", 200), at("/f/P1368606.RW2", 200), at("/f/P1368610.RW2", 300)];
  const byPath = Object.fromEntries(list.map((p) => [p.path, p]));
  const stacks = buildStacks(list);
  const time = (p: string) => stackTime(byPath[p], stacks, byPath);
  assert.equal(time("/f/P1368605_retouched.tif"), 200);
  assert.equal(time("/f/P1368605.RW2"), 200);
  // Without its original in the folder, it keeps its own.
  const alone = at("/f/q_retouched.tif", 7);
  assert.equal(stackTime(alone, buildStacks([alone]), { [alone.path]: alone }), 7);
});
