import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { QrCode, X } from "lucide-react";
import { tabletSetPhoto, tabletStart, tabletStatus, tabletStop, type TabletLinkInfo } from "../api";
import { isStreaming, RESUME_AFTER_STREAM, streamState } from "../streamHost";

interface Props {
  /** The folder open in Edit (null: none). */
  folder: string | null;
  /** The photo open in Edit (null: none). */
  path: string | null;
  /** Its edit as the engine takes it (what renderPreview gets). */
  settings: unknown;
  /** The same settings as a string, so the server hears only real changes. */
  settingsKey: string;
}

/**
 * RapidOne Streaming (Chris, 27 Nov 2026): a small QR button beside RAW / Creative. Clicking it
 * starts RapidOne's own small web server on the home network and opens a pop-up with the QR
 * code, the address and code to type, and how to connect. A dot on the button while it's on.
 * While another device is connected, this window can't be edited (a see-through cover with a
 * bar), saves nothing of its own and does no work, so the two never save over each other's edits
 * or do the same work twice; when streaming stops it reloads with the device's edits (`stop`).
 */
export default function TabletLink(props: Props) {
  // In the other device's browser: no QR button there.
  if (isStreaming) return null;
  return <TabletLinkButton {...props} />;
}

function TabletLinkButton({ folder, path, settings, settingsKey }: Props) {
  const [open, setOpen] = useState(false);
  const [info, setInfo] = useState<TabletLinkInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const settingsRef = useRef(settings);
  settingsRef.current = settings;
  const running = info?.running ?? false;
  const connected = running && (info?.connected ?? false);
  const wasConnected = useRef(false);

  // While the server runs: the open folder, photo and edit, for the browser.
  useEffect(() => {
    if (!running || connected) return;
    void tabletSetPhoto(folder, path, settingsRef.current).catch(() => {});
  }, [running, connected, folder, path, settingsKey]);

  // Whether a device is connected (and whether the server stopped by itself: idle, wrong codes).
  useEffect(() => {
    if (!running) return;
    const t = window.setInterval(() => {
      void tabletStatus()
        .then((i) => setInfo(i.running ? i : null))
        .catch(() => {});
    }, 2000);
    return () => window.clearInterval(t);
  }, [running]);

  useEffect(() => {
    streamState.connected = connected;
    if (connected) {
      wasConnected.current = true;
      setOpen(false);
    }
  }, [connected]);
  useEffect(() => () => void (streamState.connected = false), []);
  // While connected, this window's keys do nothing either (ratings, undo, sliders): the device edits.
  useEffect(() => {
    if (!connected) return;
    const block = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    window.addEventListener("keydown", block, true);
    return () => window.removeEventListener("keydown", block, true);
  }, [connected]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopImmediatePropagation();
      setOpen(false);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [open]);

  const show = async () => {
    setOpen(true);
    setError(null);
    try {
      await tabletSetPhoto(folder, path, settingsRef.current);
      setInfo(await tabletStart());
    } catch (e) {
      setError(String(e));
    }
  };

  /** Stop streaming. After a device was connected this window reloads, opening the folder and the
   *  photo the device had open, so it shows every edit and rating exactly as the device saved them
   *  (it did nothing while covered, so nothing of its own is stale or written over them). */
  const stop = async () => {
    await tabletStop().catch(() => {});
    const reload = wasConnected.current || streamState.connected;
    streamState.connected = false;
    wasConnected.current = false;
    setInfo(null);
    setOpen(false);
    if (!reload) return;
    try {
      const photo = streamState.devicePhoto ?? path;
      if (folder) localStorage.setItem("rapidone.lastFolder", folder);
      if (photo) localStorage.setItem("rapidone.lastPhoto", photo);
      sessionStorage.setItem(RESUME_AFTER_STREAM, "1");
    } catch {
      // No storage: the home screen's Resume still opens the folder.
    }
    window.location.reload();
  };

  const port = info?.address.match(/:(\d+)\/?$/)?.[1] ?? "7341";
  const code = info?.code ? `${info.code.slice(0, 3)} ${info.code.slice(3)}` : "";

  return (
    <>
      <button
        type="button"
        className={`tablet-link${running ? " tablet-link--on" : ""}${connected ? " tablet-link--connected" : ""}`}
        onClick={(e) => {
          if (e.detail > 0) e.currentTarget.blur();
          void show();
        }}
        title="RapidOne Streaming: edit on a tablet or laptop in its web browser"
        aria-label="RapidOne Streaming"
      >
        <QrCode size={20} strokeWidth={1.75} />
        {running && <span className="tablet-link__dot" aria-hidden="true" />}
      </button>
      {/* On document.body: rendered inside the bottom panel, the fixed pop-up sat in the panel's box
          instead of the window's, half off the bottom on Linux (screenshot, 29 Nov). */}
      {open && !connected && createPortal(
        <div className="about-modal" onClick={() => setOpen(false)}>
          <div className="tablet-box" onClick={(e) => e.stopPropagation()} role="dialog" aria-label="RapidOne Streaming">
            <button type="button" className="about-box__close" onClick={() => setOpen(false)} title="Close (Esc)">
              <X size={15} />
            </button>
            <h2 className="tablet-box__title">RapidOne Streaming</h2>
            {error ? (
              <p className="tablet-box__error">{error}</p>
            ) : !info ? (
              <p>Starting…</p>
            ) : (
              <>
                {info.firewall ? (
                  <div className="tablet-box__firewall">
                    <p className="tablet-box__small">
                      This computer's firewall is on and will block the other device. To let your home network in, run this once in a terminal:
                    </p>
                    <code
                      className="tablet-box__command"
                      title="Click to copy"
                      onClick={() => void navigator.clipboard?.writeText(info.firewall ?? "").catch(() => undefined)}
                    >
                      {info.firewall}
                    </code>
                  </div>
                ) : null}
                <div className="tablet-box__qr" dangerouslySetInnerHTML={{ __html: info.qrSvg }} />
                <ol className="tablet-box__steps">
                  <li>Both devices need to be on the same home network (Wi-Fi or cable).</li>
                  <li>Scan the code with the tablet's camera. On a laptop, open its web browser and type the address below, then the code.</li>
                  <li>Edit there as you would here. This computer does all the processing.</li>
                </ol>
                <div className="tablet-box__address">
                  <span>{info.address}</span>
                  <span className="tablet-box__code">{code}</span>
                </div>
                <p className="tablet-box__small">
                  While the other device is connected, this window can't be edited, so edits never clash. It updates with them when streaming stops. Streaming stops by itself after
                  30 minutes with no device.
                </p>
                <p className="tablet-box__small">
                  Streaming uses port 7341, which needs to be free on this computer. If another program has it, RapidOne picks a different one, shown in the address
                  above. If the device can't connect, allow RapidOne or port {port} through this computer's firewall.
                </p>
                <button type="button" className="tablet-box__stop" onClick={() => void stop()}>
                  Stop streaming
                </button>
              </>
            )}
          </div>
        </div>,
        document.body,
      )}
      {connected && createPortal(
        <div className="stream-cover" role="dialog" aria-label="RapidOne Streaming">
          <div className="stream-cover__bar">
            <span className="stream-cover__title">RapidOne Streaming</span>
            <span>
              Editing on another device{info?.device ? ` (${info.device})` : ""}. This window updates with those edits when streaming stops.
            </span>
            <button type="button" className="tablet-box__stop" onClick={() => void stop()}>
              Stop streaming and edit here
            </button>
          </div>
        </div>,
        document.body,
      )}
    </>
  );
}
