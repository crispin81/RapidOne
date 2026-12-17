/**
 * Colour labels (Chris, 7 Dec 2026): Red, Yellow, Green, Blue, Purple, as the standard `xmp:Label`
 * names them. Kept in the photo's `.rpd` (`label`, "" = none; sidecar.rs `set_label`), read from
 * its `.xmp` until it has one. Set from a photo's right-click menu or keys 6-9, shown as a bar
 * along the bottom of its thumbnail, and filtered on in the filmstrip and library.
 */
export const LABELS = [
  { name: "Red", colour: "#e5484d", key: "6" },
  { name: "Yellow", colour: "#f2cc2e", key: "7" },
  { name: "Green", colour: "#46a758", key: "8" },
  { name: "Blue", colour: "#3e8ef7", key: "9" },
  { name: "Purple", colour: "#9b5de5", key: "" },
] as const;

export type LabelName = (typeof LABELS)[number]["name"];

/** The label's colour, or undefined for none (or a name RapidOne doesn't have). */
export function labelColour(label: string | undefined): string | undefined {
  return LABELS.find((l) => l.name === label)?.colour;
}

/** The label a top-row digit key sets (6-9), if it is one. */
export function labelForKey(key: string): LabelName | undefined {
  return LABELS.find((l) => l.key !== "" && l.key === key)?.name;
}
