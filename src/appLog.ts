/**
 * The page's part of the app's log (src-tauri/src/applog.rs): uncaught errors, failed promises and
 * console errors / warnings, from Edit, Cull, Retouch, Stack and Stretch alike (they all run in this
 * one page). Sent in batches, at most once a second, so nothing waits on it; a flood is capped.
 * Not on a streamed tablet (its page runs in the tablet's browser, with no log of its own here).
 */
import { invoke } from "@tauri-apps/api/core";
import { isStreaming } from "./streamHost";

/** Lines kept a minute at most (the rest counted and said once). */
const PER_MINUTE = 120;
const MAX_LINE = 2000;

let queue: string[] = [];
let timer: number | null = null;
let minuteStart = 0;
let inMinute = 0;
let dropped = 0;

function describe(value: unknown): string {
  if (value instanceof Error) return value.stack && value.stack.includes(value.message) ? value.stack : `${value.name}: ${value.message}\n${value.stack ?? ""}`;
  if (typeof value === "string") return value;
  try {
    return JSON.stringify(value) ?? String(value);
  } catch {
    return String(value);
  }
}

function flush() {
  timer = null;
  if (!queue.length) return;
  const lines = queue;
  queue = [];
  invoke("app_log", { lines }).catch(() => undefined);
}

/** A line for the log (`kind`: error, warn, info). */
export function appLog(kind: string, text: string) {
  if (isStreaming) return;
  const now = Date.now();
  if (now - minuteStart > 60_000) {
    if (dropped) queue.push(`[warn] ${dropped} more page messages left out (too many in a minute)`);
    minuteStart = now;
    inMinute = 0;
    dropped = 0;
  }
  if (++inMinute > PER_MINUTE) {
    dropped++;
    return;
  }
  queue.push(`[${kind}] ${text.length > MAX_LINE ? text.slice(0, MAX_LINE) + " …" : text}`);
  if (timer === null) timer = window.setTimeout(flush, kind === "error" ? 100 : 1000);
}

let started = false;

/** Starts listening: as this file loads (main.tsx imports it before the app's own code). */
export function startAppLog() {
  if (started || isStreaming || typeof window === "undefined") return;
  started = true;
  window.addEventListener("error", (e) => {
    const where = e.filename ? ` (${e.filename.split(/[\\/]/).pop()}:${e.lineno}:${e.colno})` : "";
    appLog("error", `Uncaught: ${e.error ? describe(e.error) : e.message}${where}`);
  });
  window.addEventListener("unhandledrejection", (e) => appLog("error", `Unhandled promise: ${describe(e.reason)}`));
  for (const kind of ["error", "warn"] as const) {
    const original = console[kind].bind(console);
    console[kind] = (...args: unknown[]) => {
      original(...args);
      try {
        appLog(kind, args.map(describe).join(" "));
      } catch {
        // Never let logging break the page.
      }
    };
  }
  // The page's own start (a reload in a development copy shows up as a second one).
  appLog("info", `Page started (${navigator.userAgent.match(/(Edg|Chrome|AppleWebKit|Safari)\/[\d.]+/)?.[0] ?? "web view"})`);
  // Whatever is queued goes before the page goes (a reload or the window closing).
  window.addEventListener("pagehide", flush);
}

startAppLog();

/** What the bug report form shows from the log (`app_log_excerpt`). */
export interface LogExcerpt {
  lastUnclean: boolean;
  lines: string[];
  recent: string;
}

export function logExcerpt(maxChars: number, recentChars: number): Promise<LogExcerpt> {
  return invoke<LogExcerpt>("app_log_excerpt", { maxChars, recentChars });
}

/** Whether the last session ended without RapidOne closing normally. */
export function lastSessionCrashed(): Promise<boolean> {
  if (isStreaming) return Promise.resolve(false);
  return invoke<boolean>("app_log_unclean");
}

export function showLogFile(): Promise<void> {
  return invoke("show_log_file");
}
