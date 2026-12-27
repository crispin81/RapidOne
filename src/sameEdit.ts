/**
 * Whether two pictures' settings keys (JSON) are the same edit, however it was written down (Chris, 24 Dec).
 *
 * The same edit isn't always the same text: a photo with stars, a pick or a label has its `.rpd` written
 * again by the engine (`sidecar::write_edit`), which puts the fields in A to Z order and can change a long
 * decimal's last digit. Read back after a reopen, its crop, masks and removals then gave another key than
 * the one its kept picture was saved with, and the picture was rendered again for nothing.
 *
 * Everything else must match exactly: a setting missing on one side, or a list in another order, is another
 * edit. A key with something after its JSON (the viewer's "|depth1") matches only the very same text.
 */
export function sameEdit(a: string | undefined, b: string | undefined): boolean {
  if (a === undefined || b === undefined) return false;
  if (a === b) return true;
  try {
    return sameValue(JSON.parse(a), JSON.parse(b));
  } catch {
    return false;
  }
}

/** Far below any slider's step or a pixel of a crop, far above what rewriting a decimal changes. */
const SAME_NUMBER = 1e-9;

function sameValue(a: unknown, b: unknown): boolean {
  if (typeof a === "number" && typeof b === "number") return Math.abs(a - b) <= SAME_NUMBER;
  if (a === null || b === null || typeof a !== "object" || typeof b !== "object") return a === b;
  if (Array.isArray(a) || Array.isArray(b))
    return Array.isArray(a) && Array.isArray(b) && a.length === b.length && a.every((v, i) => sameValue(v, b[i]));
  const [x, y] = [a as Record<string, unknown>, b as Record<string, unknown>];
  const keys = Object.keys(x);
  return keys.length === Object.keys(y).length && keys.every((k) => k in y && sameValue(x[k], y[k]));
}
