import storr from "./assets/backdrop/storr.jpg";

/**
 * Each home mode's own picture for its home screen while it has no folder of its own yet (Chris, 16 Dec:
 * he'll supply one per mode). Swap the import for the mode's file in src/assets/backdrop/ when it comes
 * (e.g. astro.jpg, timelapse.jpg); until then all three are Storr, as before.
 */
export const HOME_BACKDROP: Record<"photography" | "astro" | "timelapse", string> = {
  photography: storr,
  astro: storr,
  timelapse: storr,
};
