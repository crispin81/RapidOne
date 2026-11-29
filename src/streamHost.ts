import { invoke } from "@tauri-apps/api/core";

/**
 * RapidOne Streaming, the computer's side: runs a call for the browser in this window, exactly
 * as this window's own interface would, and sends the answer back (remote.rs `desktop_call`).
 * Rust has already checked the call is an allowed Edit call on a photo in the open folder.
 */
declare global {
  interface Window {
    __RAPIDONE_STREAMING__?: boolean;
    __rapidoneStreamCall?: (id: number, command: string, args: Record<string, unknown>) => void;
  }
}

/** This interface is the one in the other device's browser. */
export const isStreaming = typeof window !== "undefined" && window.__RAPIDONE_STREAMING__ === true;

/**
 * The computer's side: a device is connected (TabletLink sets it). This window then saves no
 * edits of its own, so it never writes over the device's, and does no work; when streaming stops
 * it reloads, opening the photo the device had open (`devicePhoto`), with the edits as saved.
 */
export const streamState: { connected: boolean; devicePhoto: string | null } = { connected: false, devicePhoto: null };

/** Kept for one start of the interface: open the last folder and photo straight away (the window
 *  reloads when streaming stops, so it shows the device's edits as saved). */
export const RESUME_AFTER_STREAM = "rapidone.stream.resume";

if (typeof window !== "undefined" && !isStreaming) {
  window.__rapidoneStreamCall = (id, command, args) => {
    invoke(command, args).then(
      (value) => void invoke("remote_reply", { id, ok: true, value: value ?? null }).catch(() => undefined),
      (e) => invoke("remote_reply", { id, ok: false, value: String(e) }).catch(() => undefined),
    );
  };
}
