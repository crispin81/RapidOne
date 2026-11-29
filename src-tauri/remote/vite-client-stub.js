// RapidOne Streaming: stands in for Vite's live-reload client in the browser (a dev copy only).
// The real one would keep trying to reach Vite's own port; this keeps what the page needs:
// styles (a dev copy's CSS arrives as modules calling updateStyle) and the hot-reload hooks as no-ops.
const sheets = new Map();
export function updateStyle(id, content) {
  let s = sheets.get(id);
  if (!s) {
    s = document.createElement("style");
    s.setAttribute("type", "text/css");
    s.setAttribute("data-vite-dev-id", id);
    document.head.appendChild(s);
    sheets.set(id, s);
  }
  s.textContent = content;
}
export function removeStyle(id) {
  const s = sheets.get(id);
  if (s) {
    s.remove();
    sheets.delete(id);
  }
}
export function createHotContext() {
  const noop = () => {};
  return { data: {}, accept: noop, acceptExports: noop, dispose: noop, prune: noop, decline: noop, invalidate: noop, on: noop, off: noop, send: noop };
}
export function injectQuery(url) {
  return url;
}
export class ErrorOverlay {}
export default {};
