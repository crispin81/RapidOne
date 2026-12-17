/**
 * The interface's colours for code that draws on a canvas or sets an SVG attribute,
 * where CSS variables don't reach: read from <html> (the Neon scheme, or the Hubble
 * palette when Astro mode puts .astro there). See the --c-* variables in App.css.
 */
export function themeColour(name: "accent" | "dark2" | "ice2" | "hot", alpha = 1): string {
  const fallback = { accent: "62, 230, 255", dark2: "26, 69, 82", ice2: "190, 246, 255", hot: "255, 122, 26" }[name];
  let rgb = fallback;
  try {
    rgb = getComputedStyle(document.documentElement).getPropertyValue(`--c-${name}`).trim() || fallback;
  } catch {
    // No document (tests): the Neon scheme.
  }
  return alpha === 1 ? `rgb(${rgb})` : `rgba(${rgb}, ${alpha})`;
}
